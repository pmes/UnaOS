// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! SERWIT-1 — THE SERIAL STAGING RING: no line leaves the wire without being accounted for.
//!
//! ### The defect this exists to remove
//! `arch::serial::_print` used to acquire the UART with `try_lock()` and, on failure, **silently
//! discard the line**. The `try_lock` itself is not the bug — it is deliberate and load-bearing: a
//! panicking or IRQ-masked context must never be able to block on a console lock another core holds,
//! and the original `.lock()` shape self-deadlocked when a panic struck mid-print. The bug is what
//! happened after the `try_lock` failed: nothing. The line evaporated with no counter, no marker and
//! no trace, so a run that lost output was indistinguishable on the wire from a run that never
//! produced it.
//!
//! That matters here more than it would in most trees, because this project's verification culture is
//! *the wire*. Gates are counted by tallying `PASS` lines in `target/serial*.log`; the standing laws
//! are "facts first" and "QEMU-green is not correctness". A transport that drops lines under load
//! means (a) a gate can go red for no reason at all — a lost `PASS` reads exactly like a missing
//! fixture — and, far worse, (b) a REAL regression's `FAIL` line can vanish and the broken build reads
//! green. Attended metal captures lose evidence precisely when the machine is busiest, which is the
//! only moment the wedge and cursor investigations care about. A verification instrument that is
//! lossy under load is not a weak instrument, it is an actively misleading one.
//!
//! ### What replaces the drop
//! A fixed-size, **lock-free**, alloc-free staging ring of whole formatted lines:
//!
//! * **Uncontended** (`try_lock` succeeded): identical to before — the line goes straight at the UART
//!   — except the holder first DRAINS anything other cores staged while it was writing.
//! * **Contended** (`try_lock` failed, another core owns the UART): the caller formats its line into a
//!   claimed ring slot and returns. It never spins, never blocks, and takes no lock — the claim is one
//!   `compare_exchange` on a counter and the publish is one release store. The next core to hold the
//!   UART lock drains the slot and writes it out INTACT (whole lines, so nothing is ever interleaved
//!   or torn the way a raw byte-level fallback would be).
//! * **Ring full** (a sustained burst deeper than [`SLOTS`]): SERWIT-1B — the producer does NOT
//!   discard the line on the spot. It goes round again, up to [`BACKPRESSURE_SPINS`] times, and every
//!   turn is an attempt to make progress ITSELF rather than a wait on somebody else: re-try the UART
//!   (winning it drains the whole ring and writes this line intact) and, failing that, re-try the
//!   stage. Only when the bound expires is the line genuinely lost — and it is still COUNTED, and the
//!   next drain still emits `[serial] dropped N lines (staging ring full)` on the wire ahead of the
//!   next real line. Loss is never again silent, which is the whole point: an explicit marker turns an
//!   invisible failure into a visible, greppable one.
//! * **Panic** ([`enter_panic_mode`]): the Mutex is bypassed ENTIRELY and every byte — the staged
//!   backlog first, then the panic text — goes out through the arch's raw, lock-free, bounded UART
//!   primitive, synchronously. See the deadlock analysis below.
//!
//! ### Ordering
//! Drain happens BEFORE the holder writes its own line, so a line staged at t0 is always emitted ahead
//! of a line submitted directly at t1 > t0. The single unordered window is a few instructions wide: if
//! core A claims a slot and core B acquires the UART lock before A's release store lands, the drain
//! stops at A's not-yet-`READY` slot (it deliberately does NOT skip it — skipping would reorder) and B
//! writes first. Those two lines were concurrent anyway; no line is lost either way.
//!
//! ### SERWIT-1B — why a full ring needs BACKPRESSURE and not a bigger ring
//!
//! For its first weeks this module treated a full ring as terminal: `stage` returned `false` and the
//! line was gone. That branch was believed unreachable in practice ("a ring drained on every
//! uncontended print essentially never reaches the full-and-must-drop state"), and on the bench x86
//! machine nothing could ever prove otherwise, because that machine has no 16550 and never stages a
//! line at all (see SERWIT-1D). The moment `./arroyo test`'s x86 leg started reading its own log
//! (`arroyo/test`, 2026-08-06) the branch turned out to be reachable on **every** headless run:
//!
//! ```text
//!     :: SERWIT-1: FAIL — … sent=125 (want 125) dropped=19 truncated=0
//!        submitted=126 emitted=107 declined=0 inflight=0 balanced=true law(declined==0)=true ::
//! ```
//!
//! Note which clauses held. `sent == want`, `truncated == 0`, the conservation law **balanced**, the
//! configuration clause held. The accounting was perfect; nineteen lines were simply lost. Across four
//! runs the figure was 19–36 and tracked host load, which names the mechanism exactly.
//!
//! **It is a rate problem, not a size problem.** A producer formats a line into a slot with one
//! `memcpy`; the consumer pushes it through a 16550 a byte at a time, under TCG at some thousands of
//! times the cost. Five cores in [`serwit_worker`]'s deliberately-contending burst therefore fill any
//! finite ring and then overflow it, and the overflow is exactly `produced - consumed` for the window.
//! Sizing the ring to `(cores - 1) × burst` would make *this fixture* fit and would make the ring a
//! measurement of the fixture rather than a transport; the next burst one line longer drops again. A
//! producer that outruns its consumer without bound must be *slowed*, or it must lose data. There is
//! no third option and no depth that buys one.
//!
//! So the contended producer now applies backpressure, with three properties that keep it inside the
//! rules the rest of this module is built on:
//!
//! * **Bounded, always.** [`BACKPRESSURE_SPINS`] turns, then the line is dropped and counted precisely
//!   as before. The bound is not a tuning nicety, it is a correctness requirement: a print arriving
//!   from an exception handler that interrupted THIS core inside its own UART-locked region would spin
//!   on a holder that can never release, and an unbounded wait there is a hang. `dropped > 0` remains
//!   a FAIL and the marker still goes on the wire, so if the bound is ever reached the run says so.
//! * **It waits by working.** Each turn re-tries the UART itself, so winning the lock means draining
//!   the whole ring and writing this line intact — the producer that was stalled becomes the consumer.
//!   The wait is therefore progress-bearing, not a sleep on another core's goodwill, and it cannot
//!   livelock at the tail of a burst (the case where the last holder has finished printing forever and
//!   a pure "wait for room" would spin out its bound and drop every queued line).
//! * **It costs nothing when the ring is not full.** The loop's first turn is the pre-existing
//!   uncontended/contended path verbatim; `spins` only ever leaves 0 on a run that would previously
//!   have LOST a line. [`STALLED`] and [`STALL_SPINS_MAX`] count that, and the SERWIT-1 verdict prints
//!   both — so a green run states on the wire whether backpressure was exercised or merely present. A
//!   fix that cannot be seen working is indistinguishable from a run that got lucky.
//!
//! What this does NOT do is introduce a lock, a `lock()`, or an unbounded wait anywhere; the panic and
//! breadcrumb analyses below are unchanged, because the panic path returns before reaching any of it.
//!
//! ### Why nothing here can deadlock the panic or breadcrumb paths
//! * **No lock is introduced.** The ring is three atomics plus per-slot atomics. There is no `Mutex`,
//!   no `RwLock`, no allocation, and no reentrancy: [`try_stage`] and [`drain`] never call `serial_println!`.
//! * **WEDGE-2 / WEDGE-4 are untouched.** Those breadcrumb primitives write single bytes through
//!   `arch::serial::wedge2_raw_byte` / the raw UART sequence and deliberately acquire NOTHING. They do
//!   not enter this module at all, and this module adds no lock they could ever contend for. That
//!   property was the reason they exist (a breadcrumb that can block on a lock the wedge holds is a
//!   breadcrumb that disappears in exactly the runs it exists for) and it is preserved verbatim.
//! * **The panic path never touches the Mutex.** `enter_panic_mode` flips a relaxed `AtomicBool`
//!   before the first panic line; from then on `_print` writes raw bytes with a bounded TX-ready poll
//!   and no lock acquisition whatsoever. This is strictly BETTER than the old behaviour, where a panic
//!   that struck mid-print found the lock held by its own core, lost the `try_lock`, and dropped the
//!   entire panic message — a red screen and silence, which is precisely the failure mode the original
//!   `try_lock` comment describes surviving.
//! * **Every wait is bounded.** The only spin in the whole path is the arch's existing bounded
//!   TX-ready poll; a machine with no UART degrades rather than hangs, unchanged.
//!
//! ### Accounting
//! [`SUBMITTED`] counts every `_print`; [`EMITTED`] counts every line that actually reached the UART
//! (direct, drained, or raw); [`DECLINED`] counts lines the 16550 path refused because this machine has
//! no 16550; [`DROPPED`] counts ring-full losses; [`STAGED`] counts deferrals. The conservation law the
//! SERWIT-1 fixture ([`serwit_verdict`]) asserts is
//!
//! ```text
//!     SUBMITTED == EMITTED + DECLINED + DROPPED + in_flight()   (and, always, DROPPED == 0)
//! ```
//!
//! ### SERWIT-1D — why there are four terminal states and not three
//!
//! The law above used to read `SUBMITTED == EMITTED + DROPPED + in_flight()`, and on the bench x86
//! machine it was **structurally unpassable**: a 2012 rMBP has no 16550 at 0x3F8, so `SERIAL1` holds
//! `None`, [`note_emitted`] is unreachable, the staging branch is disabled (nobody would ever drain the
//! ring), and `EMITTED` stayed at 0 for the whole life of the boot. Every capture ever taken on that
//! bench — every one, going back months — printed
//!
//! ```text
//!     :: SERWIT-1: FAIL — sent=150 (want 150) dropped=0 truncated=0 submitted=151 emitted=0 …
//! ```
//!
//! Note the shape of that line: `sent` matched, `dropped` was 0, `truncated` was 0. Nothing was lost.
//! The witness was convicting the machine for lacking hardware it does not use, while the 150 lines
//! went out perfectly well over the FTDI cable. **That is a worse failure than the one it guards
//! against**, because an instrument that is red in every boot forever teaches every reader to skip FAIL
//! lines — and this tree has already lost a real `[wc-d]` verdict and a two-week panel regression to
//! exactly that habit.
//!
//! The fix is not to relax the law but to state the right one. A line handed to a transport that does
//! not exist on this machine ended in a **fourth** terminal state, distinct from all three others:
//!
//! * it is not `EMITTED` — no byte reached a 16550, because there is none;
//! * it is not `DROPPED` — nothing was lost; the line is on the wire via the FTDI mirror, and *that*
//!   transport's conservation law is asserted independently by SERWIT-2's `ftdi` tap;
//! * it is not in flight — it was never staged.
//!
//! So it is `DECLINED`: refused by policy, not lost. This is the same distinction [`TapCounters`]
//! already draws with `suppressed`, for the same reason — lumping "declined on purpose" in with "lost"
//! makes a silently-lossy transport indistinguishable from a correctly-quiet one.
//!
//! **This does not weaken the law.** On a machine that HAS a 16550, `UART_STATE == 1` and both
//! declining branches in `arch::serial::_print` are unreachable — they are guarded by the same single
//! fact, `guard.is_some() == false`. So `DECLINED` is provably 0 there, the verdict *asserts* it is 0
//! there, and the equation reduces term-for-term to the old one. No configuration that could fail
//! before can pass now. What changes is only that the *absent*-16550 configuration, which previously
//! had no statable law at all, now has one — and a stricter one in its own way: with no UART, `EMITTED`
//! must be exactly 0, so any future code that charges `EMITTED` for a line that reached nothing (the
//! lie the old `drain(|_| {})` told; see [`discard_staged`]) turns the verdict red.
//!
//! Before this module existed there was NO counter of any kind on any serial path — not a sequence
//! number, not a drop count, nothing. A drop was undetectable after the fact by construction; the only
//! way to notice one was to already know which line should have been there. That absence is itself the
//! finding, and closing it is half the value of this change.

use core::cell::UnsafeCell;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};

/// Ring depth in whole lines. Sized for the worst burst the boot path can produce while one core
/// holds the UART for a full line (~1 ms of 115200-baud polling): every other core can queue several
/// lines and still not reach the end.
pub const SLOTS: usize = 64;

/// SO29/DRAINCAP — **the byte ceiling on ONE drain**, and the whole of this arc's first deliverable.
///
/// ### The defect
/// The holder of the UART drains the staging ring BEFORE writing its own line (see [`drain`]), and
/// until this constant existed that drain was bounded by SLOT COUNT only — `guard > SLOTS` in
/// [`drain_into`]. A slot count is not a cost. The cost is BYTES, because the consumer is a UART that
/// moves one byte at a time: 115200 8N1 is 10 bits per byte = 11 520 B/s = **86.8 us per byte**
/// (`arch/aarch64/serial.rs`'s baud note). A full ring of ordinary 68-byte witness lines is therefore
///
/// ```text
///     64 slots x 68 B = 4 352 B  x  86.8 us/B  =  377.8 ms
/// ```
///
/// of IRQ-masked, lock-held, inline work charged to whichever core happened to print next. On
/// render13 boot 1 that core was the COMPOSITING core, and the measured drag-stall band —
/// `[comp2] max_us = 375 061 .. 617 554` over 121 spike rollups — is one ring-drain wide to 0.7 %
/// (`docs/dev/LEDGER.md` SO29, commit `0fc32a4c`). The compositor was not slow; it was paying for the
/// wire.
///
/// ### Why a BYTE budget and not a smaller ring
/// Shrinking `SLOTS` would trade the stall for loss — SERWIT-1B already proved (scratch B, ring = 4)
/// that depth is not load-bearing for correctness, only for how often a producer must push back — and
/// it would not bound the cost anyway, because one 1536-byte line costs more than twenty 68-byte ones.
/// The budget is the honest unit: it bounds what a drain can COST, in the currency the UART charges.
///
/// ### Why 192
/// One frame of UART at the cadence the compositor is trying to hold. At 60 Hz a frame is 16.667 ms,
/// and 11 520 B/s x 0.016667 s = **192.0 B**. That is the whole frame, so it is a ceiling and not a
/// target: a pass that spends its entire frame budget on the wire has composited nothing, and the
/// number is chosen so that a drain can never do worse than that.
///
/// ⚠ The SO29 row's parenthetical "~16 ms = ~1,900 bytes" is an arithmetic slip — 1 900 B at
/// 86.8 us/B is 164.9 ms, ten frames, not one. 192 B is the figure the row's OWN rate produces, and
/// the two are stated together here so the next reader does not have to re-derive which is right.
///
/// ### The bound this actually gives
/// The loop emits while `bytes_so_far < DRAIN_BYTE_BUDGET`, so the LAST line it takes may straddle the
/// budget: one drain pays at most `DRAIN_BYTE_BUDGET - 1 + <longest line drained>`. It must be written
/// that way round. A drain that refused to start a line it could not finish inside the budget would
/// never emit a line wider than the budget at all — and [`SLOT_LEN`] is 1536 — so the widest evidence
/// lines in the tree would sit in the ring forever. **At least one line always leaves.** In the
/// render13 shape that is 192 + 68 = 260 B = 22.6 ms, against 377.8 ms: a 16.7x cut, and the residue
/// is a property of the line width rather than of the ring depth.
///
/// ### Nothing is lost by capping
/// The remainder stays in the ring, in order, and rides the NEXT print — and the ring is drained on
/// every print, by every core, so "next" is soon and is not conditional on anything. A capped drain
/// changes WHEN a staged line reaches the wire, never WHETHER. The DRAINCAP fixture asserts exactly
/// that (`l1 + l2` accounts for every line the fill staged, `dropped == 0`), and SERWIT-1's
/// conservation law is the independent second check: a byte cap that lost a line would break
/// `SUBMITTED == EMITTED + DECLINED + DROPPED + in_flight()` and turn that verdict red.
///
/// Only the two `_print` hot paths take the cap ([`drain_capped`]). The panic path and the power
/// verbs call [`drain`], which is uncapped and must stay uncapped: a machine that is dying owes its
/// reader every staged byte, and there is no next print to ride.
pub const DRAIN_BYTE_BUDGET: usize = 192;

/// Maximum staged line length. Longer lines are truncated at a UTF-8 char boundary, SEALED with a
/// visible marker, and COUNTED — a shortened line must never masquerade as a whole one.
///
/// ### SERWIT-2W — why 1536, with the arithmetic
///
/// The original 240 was a guess, and it was wrong. The aarch64 seat gated SERWIT-1 into their tree and
/// immediately saw `truncated 1`: their F3/K1 witness lines run past 340 characters. **A truncated
/// REQUIRE or verdict line breaks an `awk` tally exactly as badly as a lost one**, so on that tree the
/// law "the wire may not lose lines" was not actually held — the transport was still corrupting
/// evidence under contention, just more quietly than before.
///
/// So the width was measured rather than guessed. Every `serial_print!`/`serial_println!` format string
/// in the kernel (2786 of them, both arches) was reconstructed — `\`-continuations joined, placeholders
/// charged a pessimistic 20 bytes each, the width every 16-bit register field can actually print:
///
/// ```text
///     > 240 chars: 264 format strings   ← 9.5% of the tree truncated at the old width
///     > 340 chars:  97                  ← the aarch64 seat's measured floor is NOT the maximum
///     > 512 chars:  21
///     > 768 chars:   6
///     > 896 chars:   1
///     measured maximum: 1291 chars      (`arch/aarch64/v3d.rs`, the v3d59 mainline-audit note —
///                                        a pure literal, so 1291 is exact, not an estimate)
/// ```
///
/// 1291 + the trailing newline = **1292 bytes of true worst case**. 1536 gives 244 bytes (19%) of
/// headroom over it and 655 bytes over the entire rest of the tree, and is a clean power-of-two
/// multiple of the page allocator's granularity.
///
/// **Why not 1024** (which would have covered 2785 of 2786): because it would leave exactly one line in
/// the tree truncating on every boot that enables it. A truncation counter that is permanently non-zero
/// for a known-benign reason is a counter people learn to ignore, and this arc is entirely about not
/// having instruments people learn to ignore. At 1536 the counter reads 0, so any non-zero reading is
/// news.
///
/// **Why one width and not per-arch** (which was offered): the >340 population is spread across BOTH
/// arches — `v3d.rs` and `rtl8168_tegra.rs` on aarch64, `video/wcf.rs`'s `[wc-f]` scanout rollups and
/// `arch/x86_64/syscall.rs`'s S9 verdicts on x86. Two per-arch widths would be two numbers each sized
/// against one seat's lines and silently wrong for the other's — which is the precise failure mode being
/// closed here. Both seats read one number.
///
/// **Cost, stated plainly.** `SLOTS * SLOT_LEN` = 64 × 1536 = 96 KiB of `.bss` per staging ring, and
/// there are three (the primary wire, the FTDI mirror, the flight recorder) = 288 KiB, uniform on both
/// arches and present on metal. That is the price of a transport that does not corrupt evidence, paid
/// once in BSS on machines with gigabytes.
pub const SLOT_LEN: usize = 1536;

/// Scratch width for the fixed-form loss/truncation markers. Deliberately NOT [`SLOT_LEN`]: the marker
/// buffer is a stack array inside [`drain`], which runs in the UART-locked, IRQ-masked region of every
/// print, and a 1.5 KiB frame there would be a real cost for a line that is never more than ~80 bytes.
const MARKER_LEN: usize = 128;

/// Sealed onto the end of a line that did not fit, so a human reading a capture cannot mistake a cut
/// line for a complete one. The counter says HOW MANY were cut; this says WHICH, and exactly where.
pub const TRUNCATION_MARK: &str = "…⟨SERWIT-2W: line truncated here⟩\n";

const EMPTY: u8 = 0;
const WRITING: u8 = 1;
const READY: u8 = 2;

struct Slot {
    /// `EMPTY` → claimable, `WRITING` → a writer owns it, `READY` → drainable. Published with
    /// `Release` by the writer and read with `Acquire` by the drainer, which is what makes the byte
    /// buffer's contents visible without a lock.
    state: AtomicU8,
    len: AtomicU16,
    buf: UnsafeCell<[u8; SLOT_LEN]>,
}

impl Slot {
    const fn new() -> Self {
        Slot {
            state: AtomicU8::new(EMPTY),
            len: AtomicU16::new(0),
            buf: UnsafeCell::new([0u8; SLOT_LEN]),
        }
    }
}

struct Ring {
    slots: [Slot; SLOTS],
}

// SAFETY: every field of `Slot` other than `buf` is an atomic. `buf` is only ever touched by the one
// core that won the `HEAD` compare_exchange for that sequence number (exclusive write access, slot in
// `WRITING`), or by the single drainer once the slot reads `READY` under `Acquire` (exclusive read
// access — the drainer is unique because `drain_into` holds the ring's `DRAINER` token, SR9859). The state machine
// EMPTY -> WRITING -> READY -> EMPTY is what serialises those two, so no two accesses ever overlap.
unsafe impl Sync for Ring {}

static RING: Ring = Ring {
    slots: [const { Slot::new() }; SLOTS],
};

/// Next sequence number a writer will claim. Monotonic; the slot index is `seq % SLOTS`.
static HEAD: AtomicU64 = AtomicU64::new(0);
/// Next sequence number the drainer will consume. Only ever advanced by the `DRAINER` token's holder (SR9859).
static TAIL: AtomicU64 = AtomicU64::new(0);

/// Every `_print` submission, since boot.
pub static SUBMITTED: AtomicU64 = AtomicU64::new(0);
/// Every line that actually reached the UART — direct, drained, or via the raw panic path.
pub static EMITTED: AtomicU64 = AtomicU64::new(0);
/// SERWIT-1D — lines the 16550 path DECLINED because this machine has no 16550. A terminal state of
/// its own, and emphatically not loss: the line is on the wire via the FTDI mirror, whose own law
/// SERWIT-2's `ftdi` tap asserts. Provably 0 on any machine that has a UART (both declining branches
/// are unreachable there), which is why the verdict can assert `declined == 0` in that configuration.
pub static DECLINED: AtomicU64 = AtomicU64::new(0);
/// Lines lost to a full ring, cumulative. The conservation law's error term; must read 0.
pub static DROPPED: AtomicU64 = AtomicU64::new(0);
/// Lines that took the deferred path at least once (diagnostic — a deferred line is NOT a lost one).
pub static STAGED: AtomicU64 = AtomicU64::new(0);
/// Lines that fit the ring but not [`SLOT_LEN`], cumulative.
pub static TRUNCATED: AtomicU64 = AtomicU64::new(0);

/// SERWIT-1B — how many turns a producer whose line found the ring FULL takes before it gives up and
/// counts the line lost. Each turn re-tries the UART and then the stage, so the bound is a ceiling on a
/// wait that is already making progress; it exists solely so the wait is finite.
///
/// One million matches `arch::serial::raw_byte`'s TX-ready poll, deliberately: that is this tree's one
/// existing bounded-wait magnitude, chosen for the same reason (a machine whose UART never drains must
/// degrade rather than hang), and a second, differently-argued number would be a number nobody can
/// check. Measured against it, the x86 headless burst — five cores, 125 lines, the shape that dropped
/// 19–36 lines on every run — reaches a maximum of a few thousand turns; see [`STALL_SPINS_MAX`], which
/// the SERWIT-1 verdict prints so the margin is on the wire rather than in this comment.
pub const BACKPRESSURE_SPINS: u32 = 1_000_000;

/// SERWIT-1B — lines that found the ring full and had to back-pressure. **Not loss**, and not a
/// failure: every one of these is a line the pre-backpressure transport would have had to either drop
/// or be lucky about. A non-zero reading is what proves the mechanism is engaged on this machine.
pub static STALLED: AtomicU64 = AtomicU64::new(0);
/// The deepest backpressure any single line needed, in turns. The headroom under
/// [`BACKPRESSURE_SPINS`], stated as a measurement instead of an assumption.
pub static STALL_SPINS_MAX: AtomicU32 = AtomicU32::new(0);

/// Losses not yet announced on the wire. Reset to 0 by the drain that reports them, so the marker
/// says how many lines went missing *since the last marker* rather than since boot.
static DROPPED_PENDING: AtomicU32 = AtomicU32::new(0);
static TRUNCATED_PENDING: AtomicU32 = AtomicU32::new(0);

/// Set once, by the panic handler, before it prints anything. From here on `_print` never touches the
/// UART Mutex again — see the module docs' deadlock analysis. Relaxed: it gates a diagnostic path and
/// orders nothing; the only writer stores `true` and never clears it.
pub static PANIC_MODE: AtomicBool = AtomicBool::new(false);

/// Called by the `#[panic_handler]` BEFORE its first `serial_println!`. Switches the whole serial path
/// to raw, lock-free, synchronous byte writes so the panic text reaches the wire even when this very
/// core died holding the UART Mutex (the historical failure: `try_lock` lost to itself, panic message
/// silently dropped, red screen and nothing else).
#[inline]
pub fn enter_panic_mode() {
    PANIC_MODE.store(true, Ordering::Relaxed);
}

/// True once the panic handler has taken over the serial path.
#[inline]
pub fn in_panic_mode() -> bool {
    PANIC_MODE.load(Ordering::Relaxed)
}

/// Count one `_print` submission. Called first thing in `_print`, before any decision, so the
/// conservation law covers every line no matter which branch it later takes.
#[inline]
pub fn note_submitted() {
    SUBMITTED.fetch_add(1, Ordering::Relaxed);
}

/// Count one line that actually reached the UART.
#[inline]
pub fn note_emitted() {
    EMITTED.fetch_add(1, Ordering::Relaxed);
}

/// SERWIT-1D — count one line the 16550 path declined for want of a 16550. See [`DECLINED`].
#[inline]
pub fn note_declined() {
    DECLINED.fetch_add(1, Ordering::Relaxed);
}

/// Does this machine lack a 16550, so that the DECLINED configuration law is the one to assert?
///
/// x86-only by construction. On aarch64 `SERIAL_PORT` is a unit struct whose `write_byte` is always
/// driven (PL011 or Tegra NS16550) and whose `_print` always reaches `note_emitted`, so that arch has
/// no declining branch to account for and the strict `DECLINED == 0` law is the correct one for it.
/// The `cfg` makes this a literal `false` there — the Pi/Jetson code paths are untouched, byte for
/// byte, and this whole arc is invisible from `arch/aarch64/serial.rs`.
#[inline]
fn uart_absent() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::serial::uart_absent()
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// Lines currently sitting in the ring, staged but not yet drained.
#[inline]
pub fn in_flight() -> u64 {
    HEAD.load(Ordering::Acquire)
        .wrapping_sub(TAIL.load(Ordering::Acquire))
}

/// SERWIT-2W — overwrite the tail of a truncated line with [`TRUNCATION_MARK`], in place, at a UTF-8
/// char boundary. `n` is the current length and is updated to the sealed length.
///
/// Backing up rather than appending is deliberate: the buffer is already full, and a marker that only
/// appeared when there happened to be room would be absent exactly on the longest lines — the ones that
/// most need it.
///
/// # Safety
/// `buf` must be valid for `cap` bytes and `*n <= cap`.
fn seal_truncation(buf: *mut u8, cap: usize, n: &mut usize) {
    let mark = TRUNCATION_MARK.as_bytes();
    if cap < mark.len() {
        return;
    }
    let mut at = (*n).min(cap - mark.len());
    // Do not cut a multi-byte char in half while backing up.
    // SAFETY: `at < cap` and the buffer holds `*n >= at` initialised bytes.
    while at > 0 && (unsafe { *buf.add(at) } & 0xC0) == 0x80 {
        at -= 1;
    }
    // SAFETY: `at + mark.len() <= cap` by the `min` above.
    unsafe { core::ptr::copy_nonoverlapping(mark.as_ptr(), buf.add(at), mark.len()) };
    *n = at + mark.len();
}

/// Formats into a claimed slot's byte buffer, truncating at a UTF-8 char boundary rather than
/// splitting a multi-byte sequence — the drain re-reads the buffer as `str`, and a torn char there
/// would cost the WHOLE line rather than its tail.
struct SlotWriter {
    buf: *mut u8,
    n: usize,
    truncated: bool,
}

impl Write for SlotWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let room = SLOT_LEN - self.n;
        let take = if bytes.len() <= room {
            bytes.len()
        } else {
            self.truncated = true;
            // Back off to a char boundary: continuation bytes are 0b10xxxxxx.
            let mut k = room;
            while k > 0 && (bytes[k] & 0xC0) == 0x80 {
                k -= 1;
            }
            k
        };
        if take > 0 {
            // SAFETY: this writer owns the slot exclusively (it won the HEAD claim and the slot is in
            // `WRITING`), and `self.n + take <= SLOT_LEN` by construction above.
            unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), self.buf.add(self.n), take) };
            self.n += take;
        }
        Ok(())
    }
}

/// Count one line as genuinely lost: cumulatively, and as not-yet-announced so the next drain puts it
/// on the wire. Split out of the old `stage` by SERWIT-1B so a caller that means to RETRY a full ring can do
/// so without the first attempt having already written the line off.
#[inline]
pub fn note_dropped() {
    DROPPED.fetch_add(1, Ordering::Relaxed);
    DROPPED_PENDING.fetch_add(1, Ordering::Relaxed);
}

/// SERWIT-1B — record that one line had to back-pressure, and how deep it went. See [`STALLED`].
#[inline]
pub fn note_stalled(spins: u32) {
    STALLED.fetch_add(1, Ordering::Relaxed);
    STALL_SPINS_MAX.fetch_max(spins, Ordering::Relaxed);
}

// ── SERWIT-1B PARITY: ONE contended-producer policy, shared by both arches ───────────────────────
//
// ### The defect this removes
// `pub fn stage(args) -> bool` used to live here: try the ring once, and on a full ring write the line
// off on the spot (`note_dropped`). x86's `_print` never called it — it had the bounded retry loop
// SERWIT-1B installed — but **aarch64's `_print` called nothing else**, so on that arch a full ring was
// terminal on the first turn. That is the whole of render13 boot 1's
// `[serial] dropped 5331 lines in 192 events` with a stall count of zero: the accounting was honest,
// the marker was on the wire, and 5 331 lines were still gone that x86 would have kept.
//
// `stage` is DELETED rather than deprecated. The go-red for "an arch regresses to drop-instantly" must
// not be a reviewer noticing; it is the compiler refusing to resolve the name. There is now exactly one
// spelling of the contended path, [`defer_contended`], and exactly one policy behind it,
// [`defer_policy`] — whose rows are pinned in the build below.

/// SERWIT-1B — what a contended producer does with ONE turn. Three outcomes, and the distinction
/// between the first two is the law this module exists for: **a deferred line is not a lost one.**
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Defer {
    /// The line is in the ring. The next UART holder emits it intact and in order. NOT a loss, and
    /// not an error — this is the overwhelmingly common outcome and the wait-free one.
    Staged,
    /// The ring was full and the bound has NOT expired. Go round: re-try the UART (winning it drains
    /// the ring and writes this line intact), then re-try the stage. The wait is progress-bearing.
    Retry,
    /// The ring was full and the bound expired. The line is genuinely lost — counted in [`DROPPED`],
    /// announced by the next drain as `[serial] dropped N lines`, and a SERWIT-1 FAIL.
    Lost,
}

/// The policy itself: pure, `const`-evaluable, and the ONLY place either arch decides what a contended
/// line's fate is. `staged` is whether [`try_stage`] found room this turn; `spins` is how many turns
/// this line has already spent; `limit` is [`BACKPRESSURE_SPINS`].
///
/// The bound is a correctness requirement and not a tuning knob — a print arriving from an exception
/// handler that interrupted THIS core inside its own UART-locked region would otherwise spin on a
/// holder that can never release, and an unbounded wait there is a hang. See the module docs.
#[inline]
pub const fn defer_policy(staged: bool, spins: u32, limit: u32) -> Defer {
    if staged {
        Defer::Staged
    } else if spins >= limit {
        Defer::Lost
    } else {
        Defer::Retry
    }
}

// ── THE BACKPRESSURE TRUTH TABLE: checked by the compiler, both arches, every `./arroyo check` ───
// Same idiom and the same reason as SERWIT-LAW's table below: the go-red paths of a policy must be
// demonstrable without booting the machine it runs on, and a table re-typed into a scratch file proves
// nothing about the policy that ships. Pure integer arithmetic; not one byte of code is emitted.
//
// Row 2 is the aarch64 defect, stated as an assertion. Before this arc, a full ring on the FIRST turn
// meant `Lost` on that arch; here it is `Retry`, and the row fails to compile if that is ever undone.
const _: () = assert!(
    matches!(defer_policy(true, 0, BACKPRESSURE_SPINS), Defer::Staged),
    "a line that fit the ring is DEFERRED, never lost"
);
const _: () = assert!(
    matches!(defer_policy(false, 0, BACKPRESSURE_SPINS), Defer::Retry),
    "THE aarch64 DEFECT: a full ring on the first turn must back-pressure, never drop"
);
const _: () = assert!(
    matches!(
        defer_policy(false, BACKPRESSURE_SPINS - 1, BACKPRESSURE_SPINS),
        Defer::Retry
    ),
    "one turn left under the bound is still a turn"
);
const _: () = assert!(
    matches!(
        defer_policy(false, BACKPRESSURE_SPINS, BACKPRESSURE_SPINS),
        Defer::Lost
    ),
    "the bound is a CEILING: past it the line is lost, and must be counted"
);
const _: () = assert!(
    matches!(
        defer_policy(true, BACKPRESSURE_SPINS, BACKPRESSURE_SPINS),
        Defer::Staged
    ),
    "a line that fit is never lost, however long it waited — room beats the bound"
);
const _: () = assert!(
    matches!(defer_policy(false, 0, 0), Defer::Lost),
    "a ZERO bound is the pre-SERWIT-1B transport, and it is what `stage()` used to be"
);

/// SERWIT-1B — one turn of the contended path, effects included. **Both arches' `_print` call this and
/// nothing else**; it is what makes the two transports one transport.
///
/// Returns [`Defer::Retry`] when the caller must go round — and the caller's next turn re-tries the
/// UART first, which is what makes the wait progress-bearing rather than a sleep on another core's
/// goodwill. `spins` is the caller's own counter so it can feed [`note_stalled`] afterwards.
pub fn defer_contended(args: fmt::Arguments, spins: &mut u32) -> Defer {
    match defer_policy(try_stage(args), *spins, BACKPRESSURE_SPINS) {
        Defer::Staged => Defer::Staged,
        Defer::Lost => {
            // Counted in `DROPPED`, announced by the next drain, and still a SERWIT-1 FAIL. The law
            // does not bend for the fix that was supposed to satisfy it.
            note_dropped(); note_lost_tag(args); // SERIALLINELOSS (SR10273): the lost line's tag for the marker's `last=` (file tail). LINE-NEUTRAL, code before the comment.
            Defer::Lost
        }
        Defer::Retry => {
            *spins += 1;
            core::hint::spin_loop();
            Defer::Retry
        }
    }
}

/// PUMPSERIAL (SR11072): [`defer_contended`] for a caller that must not wait: staged now, or lost now, counted and announced the same way.
pub fn defer_now(args: fmt::Arguments) {
    if !matches!(defer_policy(try_stage(args), 0, 0), Defer::Staged) {
        note_dropped();
        note_lost_tag(args);
        NOW_LOST.fetch_add(1, Ordering::Relaxed);
    }
}

/// Of [`DROPPED`], the lines of callers that may not wait.
pub static NOW_LOST: AtomicU64 = AtomicU64::new(0);

/// Defer one line into the ring. Returns `false` if the ring was FULL, having counted nothing — the
/// line's fate is the caller's to decide (retry, or [`note_dropped`]).
///
/// Lock-free and wait-free apart from the CAS retry loop: no spin on another core's progress, no
/// allocation, and no call back into `serial_println!`. Safe from an IRQ-masked or fault context.
pub fn try_stage(args: fmt::Arguments) -> bool {
    let seq = loop {
        let head = HEAD.load(Ordering::Acquire);
        let tail = TAIL.load(Ordering::Acquire);
        if head.wrapping_sub(tail) >= SLOTS as u64 {
            return false;
        }
        if HEAD
            .compare_exchange_weak(head, head + 1, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            break head;
        }
        core::hint::spin_loop();
    };

    let slot = &RING.slots[(seq % SLOTS as u64) as usize];
    // The slot is guaranteed EMPTY: `head - tail < SLOTS` means sequence `seq - SLOTS` was already
    // consumed, and the drainer stores `EMPTY` (Release) BEFORE advancing `TAIL` (Release) — which the
    // `TAIL` Acquire load above synchronises with.
    slot.state.store(WRITING, Ordering::Relaxed);
    let mut w = SlotWriter {
        buf: slot.buf.get() as *mut u8,
        n: 0,
        truncated: false,
    };
    let _ = w.write_fmt(args);
    if w.truncated {
        // SERWIT-2W: seal the cut so the wire itself says the line is short. A counter alone leaves the
        // reader of a capture unable to tell WHICH line was clipped.
        seal_truncation(w.buf, SLOT_LEN, &mut w.n);
        TRUNCATED.fetch_add(1, Ordering::Relaxed);
        TRUNCATED_PENDING.fetch_add(1, Ordering::Relaxed);
    }
    slot.len.store(w.n as u16, Ordering::Relaxed);
    slot.state.store(READY, Ordering::Release);
    STAGED.fetch_add(1, Ordering::Relaxed);
    true
}

/// Emit every staged line, in order, through `emit`, then announce any losses.
///
/// **Caller contract:** the caller must hold the UART exclusively (the arch's `SERIAL1`/`SERIAL_PORT`
/// Mutex, or — in panic mode — sole ownership of a dying machine). That is what makes the drainer
/// unique and lets it read slot buffers without synchronising against another reader.
///
/// Stops at the first slot that is claimed but not yet published rather than skipping it: skipping
/// would reorder the wire, and the staging writer is a handful of instructions from publishing, so the
/// next drain picks it up. Bounded by [`SLOTS`] iterations, so this cannot lengthen a print unboundedly.
pub fn drain<F: FnMut(&str)>(emit: F) {
    drain_into(emit, &EMITTED, true, usize::MAX);
}

/// SO29/DRAINCAP — [`drain`] with the [`DRAIN_BYTE_BUDGET`] byte ceiling applied. **This is the
/// spelling both arches' `_print` use**, and the only one that runs inside a composite pass.
///
/// Same contract, same order, same accounting as [`drain`]; the single difference is that the loop
/// stops once it has emitted `DRAIN_BYTE_BUDGET` bytes, leaving the remainder in the ring for the next
/// print. See [`DRAIN_BYTE_BUDGET`] for the arithmetic and for why the cap cannot lose a line.
pub fn drain_capped<F: FnMut(&str)>(emit: F) { #[cfg(feature = "witness")] wire_measured(emit); // SERWIRE (SO45) — the odometer goes HERE, on the one spelling both arches' `_print` uses, so what it reports is the cost of the drain SO31 capped and of nothing else. ⚠ LINE-NEUTRAL fold onto the SIGNATURE line, before any `//`: the body below keeps its own line and its own line NUMBER, or every `panic::Location` under it in this file moves in the knob-off image (LEDGER P7). Two exclusive `cfg`s rather than an early `return`, because a `return` would leave the line below type-checked against a moved `emit`.
    #[cfg(not(feature = "witness"))] drain_into(emit, &EMITTED, true, DRAIN_BYTE_BUDGET); // ⚠ SAME-LINE fold: the call, its arguments and its line number are unchanged; only the `cfg` is new, and it is TRUE in every build that does not arm `witness` — which is every default and every media build (LAWS §5, orin 20).
}

/// The budget predicate, split out so it is `const`-evaluable and its go-red rows can be pinned in the
/// build like [`SerwitTally`]'s. `bytes` is what this drain has already emitted.
///
/// Strictly `<`, so the budget is spent BEFORE the test rather than after it: the first line always
/// leaves (`0 < budget` for any budget >= 1), which is the property that keeps a line wider than the
/// budget from being stuck in the ring forever.
#[inline]
pub const fn drain_may_continue(bytes: usize, budget: usize) -> bool {
    bytes < budget
}

// ── THE BUDGET TRUTH TABLE: checked by the compiler, both arches, every `./arroyo check` ─────────
// Pure integer arithmetic, so the rows cost not one byte of code. The first row is the one that
// matters: a drain that has emitted nothing may ALWAYS take a line, however wide, or the widest
// evidence lines in the tree never leave the ring.
const _: () = assert!(
    drain_may_continue(0, DRAIN_BYTE_BUDGET),
    "an empty drain must always take its first line, whatever its width"
);
const _: () = assert!(
    drain_may_continue(DRAIN_BYTE_BUDGET - 1, DRAIN_BYTE_BUDGET),
    "one byte of budget left is still budget"
);
const _: () = assert!(
    !drain_may_continue(DRAIN_BYTE_BUDGET, DRAIN_BYTE_BUDGET),
    "the budget spent exactly is the budget spent: stop"
);
const _: () = assert!(
    !drain_may_continue(4352, DRAIN_BYTE_BUDGET),
    "SO29's whole ring (64 x 68 B = 4352 B = 377.8 ms) is far past the budget: stop"
);
const _: () = assert!(
    drain_may_continue(4352, usize::MAX),
    "the uncapped spelling (panic, power verbs) is not bounded by bytes at all"
);

// ── PWRDRAIN (SO31 part 3, trunk queue §1 (f)) — the power verbs flush the ring before the SMC ──
//
// ### The defect
// `power.rs`'s verbs printed their announce line and then called the firmware: PSCI `SYSTEM_OFF` /
// `SYSTEM_RESET` through the SMC on aarch64, ACPI S5 on x86. Both announce through `_print`, which on a
// contended lock DEFERS into this ring — and then the power call takes the machine. **A deferred line
// is not a lost one only for as long as there is a next print.** A power verb is the one context where
// there is not: the ring dies with the power, and on a flooded ring (render13 boot 1 was dropping
// 5 331 lines) the last lines before `SYSTEM_OFF` — including the verb's own witness — go with it.
//
// ### The fix
// One uncapped full drain, through the arch's raw lock-free bounded UART primitive, immediately before
// the firmware call, and then a witness saying what it flushed. Three properties, each load-bearing:
//
//   * **Uncapped.** [`DRAIN_BYTE_BUDGET`] exists so a COMPOSITE PASS cannot be stretched by the wire;
//     a machine that is powering off has no frame to protect and no next print to defer to. It owes
//     its reader every staged byte. This is the same reason the panic path keeps [`drain`].
//   * **Bounded anyway.** `drain_into`'s slot guard bounds the LOOP at [`SLOTS`] + 1 iterations, so
//     "every staged line" is a finite statement, and the arch's TX-ready poll under `raw_write_str` is
//     itself bounded — a machine whose UART never drains degrades instead of hanging the shutdown.
//   * **Raw, but the WHOLE SINK SET** (SINKDRAIN). The witness must not be able to take the very
//     branch it is reporting on, so this never re-enters `_print` — but "raw" used to mean ONE arch
//     port, and a board whose console is not that port (the rMBP: no 16550, the console is the FTDI
//     cable) got nothing at all. [`sink_write`] is the fix: every sink, none of `_print`'s locks.
//
// The witness is `[pwrreboot]` / `[pwrshutoff]`, `power.rs`'s own families, subsystem-named and never
// board-named (`docs/dev/LAWS.md` §3). Both tokens are 11+ bytes with their brackets, so they survive
// LLVM's <=8-byte immediate encoding and `LC_ALL=C grep -a -o -F 'ring drained'` finds them in the
// artifact — which is how `UNAOS_TEGRA=1 ./arroyo esp-jetson` certifies this half.

/// Flush the whole staging ring at a power verb, then say what was flushed. `tag` is the caller's
/// witness family without brackets (`"pwrshutoff"`, `"pwrreboot"`).
///
/// Emits `[<tag>] ring drained lines=N bytes=M` (x86 also ` mirror=ok|SKIPPED`) through the same
/// SINK SET, so the reader of a capture can tell "the ring was empty" (`lines=0`) from "it held 61
/// lines and they made it" — and, if that line is missing, that the machine died before this point.
///
/// Returns the same `(lines, bytes)` it printed, so [`pwrdrain_selftest`] can assert on the numbers
/// rather than on the shape of a string. The power verbs ignore it: past their call site there is no
/// code left to react.
pub fn power_drain(tag: &str) -> (u64, usize) {
    let mut lines = 0u64;
    let mut bytes = 0usize; let _mirror0 = mirror_dropped(); // SINKDRAIN: the mirror's loss ledger BEFORE this drain, so the tally below reports what the added sink actually took rather than asserting it.
    drain(|s| {
        lines += 1;
        bytes += s.len();
        sink_write(s);
    });
    // Marker-sized scratch, not slot-sized: the same reasoning as [`MARKER_LEN`], and this frame sits
    // on the stack of a verb that is about to hand the machine to the firmware.
    let mut buf = [0u8; MARKER_LEN];
    let mut w = BoundedWriter {
        buf: buf.as_mut_ptr(),
        cap: MARKER_LEN,
        n: 0,
        truncated: false,
    };
    #[cfg(target_arch = "x86_64")] let _ = write!(w, "[{}] ring drained lines={} bytes={} mirror={}\n", tag, lines, bytes, mirror_note(_mirror0)); #[cfg(not(target_arch = "x86_64"))] let _ = write!(w, "[{}] ring drained lines={} bytes={}\n", tag, lines, bytes); // SINKDRAIN — the aarch64 spelling is the PRE-SINKDRAIN one, literal for literal and argument for argument, because that arch's `_print` sink set is the UART alone: there is no mirror to report and nothing in this line may move. Both statements ride ONE physical line so no `panic::Location` below shifts on either arch.
    let n = w.n;
    if let Ok(s) = core::str::from_utf8(&buf[..n]) {
        // Deliberately NOT counted in `EMITTED`, for the same reason `report_losses`' marker is not:
        // nobody submitted it, and counting it would corrupt the conservation law.
        sink_write(s);
    }
    (lines, bytes)
}

/// SERWIT-1D — empty the staging ring on a machine that has NO 16550, charging every line to
/// [`DECLINED`] instead of [`EMITTED`].
///
/// This is what the no-UART branch of `arch::serial::_print` used to do as `drain(|_| {})`, and that
/// spelling was an accounting lie: [`drain`] charges `EMITTED` for every line it consumes, so lines
/// thrown into a `|_| {}` sink were counted as having reached the wire. It was invisible only because
/// the verdict on that machine was already permanently red. (The window is narrow but real: lines can
/// be staged before `UART_STATE` resolves to "absent", and those are exactly the lines this drains.)
///
/// [`report_losses`] is deliberately NOT run here: its only sink is the absent UART, so announcing into
/// a no-op sink would clear `DROPPED_PENDING` without any reader ever seeing the marker. `DROPPED` is
/// cumulative and is what the verdict asserts on, so nothing is lost by leaving the pending count
/// standing.
pub fn discard_staged() {
    drain_into(|_| {}, &DECLINED, false, usize::MAX);
}

fn drain_into<F: FnMut(&str)>(mut emit: F, ledger: &AtomicU64, announce: bool, budget: usize) {
    let Some(_drainer) = Drainer::take(budget == usize::MAX) else { return; }; let mut guard = 0usize; // SR9859 (L2-WEDGE): ONE consumer, enforced here — a second drainer rewinds `TAIL` and wedges the ring for good (file tail). The uncapped spelling waits for the holder, bounded; a capped one leaves the ring to it. ⚠ LINE-NEUTRAL fold, code before the comment.
    // SO29/DRAINCAP: what this drain has already put on the wire, in BYTES — the currency the UART
    // charges (86.8 us each at 115200 8N1). The slot guard below bounds the LOOP; this bounds the COST.
    let mut paid = 0usize;
    loop {
        if guard > SLOTS {
            break;
        }
        if !drain_may_continue(paid, budget) {
            // Budget spent. The remainder stays staged, IN ORDER, and rides the next print — the ring
            // is drained by every print on every core, so nothing here is lost, only deferred. The
            // loss marker below is deliberately still emitted: a pending drop must not wait on a
            // budget, because the reader who needs it is reading a run that is already short.
            break;
        }
        guard += 1;
        let tail = TAIL.load(Ordering::Relaxed);
        if tail == HEAD.load(Ordering::Acquire) {
            break;
        }
        let slot = &RING.slots[(tail % SLOTS as u64) as usize];
        if slot.state.load(Ordering::Acquire) != READY {
            break; // a writer is mid-publish; leave the line for the next drain, in order
        }
        let n = slot.len.load(Ordering::Relaxed) as usize;
        // SAFETY: the slot is READY, so its writer is finished and released; this is the only reader.
        let full: &[u8; SLOT_LEN] = unsafe { &*slot.buf.get() };
        let bytes = &full[..n.min(SLOT_LEN)];
        if let Ok(s) = core::str::from_utf8(bytes) {
            emit(s);
        }
        // Charged whether or not the line was valid UTF-8: the slot is consumed either way, and the
        // budget is a statement about what this drain COST the holder, not about what a reader got.
        paid += n.min(SLOT_LEN);
        ledger.fetch_add(1, Ordering::Relaxed);
        slot.state.store(EMPTY, Ordering::Release);
        TAIL.store(tail.wrapping_add(1), Ordering::Release);
    }
    if announce {
        report_losses(&mut emit);
    }
}

/// Put any un-announced loss on the wire as a real, greppable line. This is the sentence that turns a
/// silent transport failure into evidence: a run whose `PASS` tally is short now says so out loud
/// instead of leaving the reader to guess between "the fixture never ran" and "the line was eaten".
fn report_losses<F: FnMut(&str)>(emit: &mut F) {
    let dropped = DROPPED_PENDING.swap(0, Ordering::Relaxed);
    let truncated = TRUNCATED_PENDING.swap(0, Ordering::Relaxed);
    if dropped == 0 && truncated == 0 {
        return;
    }
    // SERWIT-2W: a fixed-form marker needs marker-sized scratch, not slot-sized. See [`MARKER_LEN`].
    let mut buf = [0u8; MARKER_LEN];
    let mut w = BoundedWriter {
        buf: buf.as_mut_ptr(),
        cap: MARKER_LEN,
        n: 0,
        truncated: false,
    };
    let _ = if dropped == 0 { write!(
        w,
        "[serial] dropped {} lines, truncated {} (staging ring full, depth {})\n",
        dropped, truncated, SLOTS
    ) } else { let mut t = [0u8; 8]; write!(w, "[serial] dropped {} lines, truncated {} (staging ring full, depth {}) last={} -> FAIL ::\n", dropped, truncated, SLOTS, lost_tag_str(&mut t)) }; // SERIALLINELOSS (SR10273): a LOSS is a verdict. ASCII-only tag (`lost_tag_str`, file tail) and `-> FAIL ::` last, so the marker is always valid UTF-8 and the verdict is never the part `MARKER_LEN` cuts (111 B at u32 maxima). A truncation-only marker keeps its text: that line is on the wire, sealed. LINE-NEUTRAL, code before the comment.
    let n = w.n;
    if let Ok(s) = core::str::from_utf8(&buf[..n]) {
        // Deliberately NOT counted in `EMITTED`: that counter means "submitted lines that reached the
        // UART", and this marker was never submitted by anyone. Counting it would break the
        // conservation law by exactly the number of markers, i.e. it would corrupt the accounting in
        // precisely the runs where the accounting matters most.
        emit(s);
    }
}

// ── SERWIT-1: the multi-core serial stress witness ───────────────────────────────────────────────
//
// The fixture that proves the property, in the tree's existing U*x/witness idiom rather than a
// parallel harness: several cores hammer `serial_println!` at once with SEQUENCE-NUMBERED lines, and
// the BSP then asserts the conservation law above. Two independent proofs come out of one run:
//
//   1. **In-kernel** — `SUBMITTED == EMITTED + DECLINED + DROPPED + in_flight()` with `DROPPED == 0`,
//      plus the configuration clause of [`SerwitTally::config_law`]. This is the assertion the
//      `-> PASS` verdict is made of.
//   2. **On the wire** — every stress line carries `c=<core> n=<seq>`, so the log itself can be
//      checked externally (`awk '/\[serwit\]/' target/serial.log | wc -l` must equal cores × burst).
//      A counter that agreed with itself while the wire lost lines would be a worthless instrument;
//      numbering the lines is what makes the counter falsifiable.
//
// The burst is deliberately shaped to CONTEND: every worker starts on a released gate and prints back
// to back with no yield, so the `try_lock` in `_print` fails constantly. On the pre-fix tree this is
// the shape that made lines evaporate.

/// Lines each worker core prints. Large enough to overlap the workers' UART time by a wide margin at
/// 115200 baud, small enough not to stretch the headless run.
const SERWIT_BURST: u64 = 24;

/// Released by the BSP once every worker is spawned, so the bursts overlap instead of trickling.
static SERWIT_GO: AtomicBool = AtomicBool::new(false);
/// Workers that have finished their burst.
static SERWIT_DONE: AtomicU32 = AtomicU32::new(0);
/// Lines the workers believe they submitted — cross-checks `SUBMITTED`'s delta from the other side.
static SERWIT_SENT: AtomicU64 = AtomicU64::new(0);

// ── SERWIT-3: the WIDE-LINE leg ──────────────────────────────────────────────────────────────────
//
// The 240-byte slot was a guess, and it cost the aarch64 seat a `truncated 1` on their very first
// gated run: their F3/K1 witnesses run past 340 characters. A truncated verdict line breaks an `awk`
// tally exactly as badly as a lost one, so a transport that silently clips wide lines has not actually
// stopped lying — it has only changed how. This leg exists so the width can never quietly regress:
// every worker also emits ONE line at the widest realistic size, THROUGH THE CONTENDED PATH, and the
// verdict asserts that not one of them was clipped.
//
// The line is END-SENTINELLED on purpose. The in-kernel assertion (`TRUNCATED` delta == 0) and the
// on-the-wire check are independent: `awk '/SERWIT3-END/' target/serial.log | wc -l` must equal the
// worker count, and a clipped line loses its sentinel by construction (truncation takes the TAIL). A
// counter that only ever agreed with itself would prove nothing — the same reasoning SERWIT-1 used to
// sequence-number its burst.

/// 1248 characters of ballast (78 × 16). Emitted, the line is
/// `"[serwit3] c=N width-probe " + PAD + " SERWIT3-END\n"` = 1248 + 39 = **1287 bytes**, which sits
/// within five bytes of the tree's measured worst case (`arch/aarch64/v3d.rs`'s 1291-char audit note).
/// So this leg exercises the ACTUAL maximum a boot can emit, not a comfortable sample of it — a probe
/// sized well under the real maximum would pass on a width that still clips real lines, which is
/// precisely the failure being closed.
const SERWIT_PAD: &str = concat!(
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 1
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 2
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 3
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 4
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 5
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 6
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 7
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 8
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 9
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 10
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 11
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 12
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 13
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 14
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 15
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 16
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 17
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 18
    "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", // 19
    "0123456789ABCDEF0123456789ABCDEF",                                 // 19.5 -> 1248
);

/// `TRUNCATED` at the moment the gate opened, so the verdict asserts on the WINDOW's delta.
static SERWIT_TRUNC_BASE: AtomicU64 = AtomicU64::new(0);

/// `DECLINED` at the moment the counters were snapshotted, so the verdict asserts on the WINDOW's
/// delta like every other term. Baselined inside [`serwit_snapshot`] rather than returned from it:
/// that is the exact instant `base_submitted` is taken, and the two must share one instant or the
/// equation acquires a spurious slack. (`serwit_snapshot`'s signature belongs to a call site in
/// `main.rs`; SERWIT-3 baselines `TRUNCATED` the same way, for the same reason.)
static SERWIT_DECLINED_BASE: AtomicU64 = AtomicU64::new(0);

// ─────────────────────────────────────────────────────────── BEGIN SERWIT-LAW ───────────────────────
// Everything between these markers is PURE — no atomics, no `no_std` intrinsics, no I/O — so the law
// can be extracted verbatim and exercised off-target. That is deliberate: the go-red paths of a witness
// must be demonstrable without booting the machine the witness runs on, and a truth table produced by
// re-typing the predicate into a scratch file proves nothing about the predicate that ships.

/// One SERWIT-1 window's tallies, as deltas across the stress window.
#[derive(Clone, Copy)]
pub struct SerwitTally {
    /// Lines the workers believe they submitted (their own count, from the other side).
    pub sent: u64,
    /// Lines the workers were supposed to submit.
    pub want: u64,
    /// `SUBMITTED` delta — every `_print` in the window, including the verdict's own header line.
    pub submitted: u64,
    /// `EMITTED` delta — lines that reached a real 16550.
    pub emitted: u64,
    /// `DECLINED` delta — lines the 16550 path refused for want of a 16550.
    pub declined: u64,
    /// `DROPPED` delta — ring-full losses. Must be 0.
    pub dropped: u64,
    /// `TRUNCATED` delta — lines that reached the ring but not intact. Must be 0.
    pub truncated: u64,
    /// Lines still sitting in the staging ring.
    pub inflight: u64,
    /// The configuration: is there no 16550 on this machine?
    pub uart_absent: bool,
}

impl SerwitTally {
    /// **Conservation.** Every submitted line ended in exactly one terminal state. This is the clause
    /// that catches the original defect — a line that evaporates with no counter leaves `submitted`
    /// with no matching term, and the equality fails by exactly the number of vanished lines.
    pub const fn balanced(&self) -> bool {
        self.submitted == self.emitted + self.declined + self.dropped + self.inflight
    }

    /// **The configuration clause**, and the reason the verdict names the transport on the wire.
    ///
    /// * A machine WITH a 16550 must decline nothing: both declining branches are guarded by
    ///   `guard.is_some() == false`, so a non-zero `declined` there means lines were silently withheld
    ///   from a working UART.
    /// * A machine WITHOUT one must emit nothing: `note_emitted` is unreachable, so a non-zero
    ///   `emitted` there means something charged the "reached the wire" ledger for a line that reached
    ///   nothing — the exact lie `drain(|_| {})` used to tell.
    ///
    /// Each configuration therefore asserts the term the other one cannot check. Neither is a
    /// weakening: the clause is an ADDITIONAL requirement on top of [`balanced`](Self::balanced), and
    /// on a UART-bearing machine `declined == 0` collapses the conservation equation back, term for
    /// term, to the three-state law this replaced.
    pub const fn config_law(&self) -> bool {
        if self.uart_absent {
            self.emitted == 0
        } else {
            self.declined == 0
        }
    }

    /// The full verdict. PASS demands all five clauses at once.
    pub const fn passes(&self) -> bool {
        self.sent == self.want
            && self.dropped == 0
            && self.truncated == 0
            && self.balanced()
            && self.config_law()
    }

    /// The transport that actually carried the window's lines, for the wire.
    pub fn carrier(&self) -> &'static str {
        if self.uart_absent {
            "ftdi-mirror"
        } else {
            "16550@0x3F8"
        }
    }

    /// The configuration clause, spelled for the wire, so a reader can tell WHICH law was asserted
    /// without knowing the machine.
    pub fn config_law_name(&self) -> &'static str {
        if self.uart_absent {
            "emitted==0"
        } else {
            "declined==0"
        }
    }
}

/// A tally for the truth table below. Argument order is the struct's field order:
/// `sent, want, submitted, emitted, declined, dropped, truncated, inflight, uart_absent`.
const fn tally(
    sent: u64,
    want: u64,
    submitted: u64,
    emitted: u64,
    declined: u64,
    dropped: u64,
    truncated: u64,
    inflight: u64,
    uart_absent: bool,
) -> SerwitTally {
    SerwitTally {
        sent,
        want,
        submitted,
        emitted,
        declined,
        dropped,
        truncated,
        inflight,
        uart_absent,
    }
}

// ── THE TRUTH TABLE: what this witness can still catch, checked by the compiler ──────────────────
//
// The law is pure integer arithmetic, so it is `const`-evaluable, so its go-red paths can be asserted
// at COMPILE TIME — every `./arroyo check`, on both arches, for free, emitting not one byte of code.
// That is the point. The failure mode this whole change exists to remove is an instrument that carries
// no information: a verdict red in every boot teaches readers to skip it, and a verdict that cannot go
// red is strictly worse because it *looks* like evidence. A truth table pinned in the build is what
// stops the second failure from replacing the first — an edit that relaxes the predicate into
// unconditional PASS does not merely go unnoticed, it fails to compile.
//
// Numbers are the bench's real shape: 6 workers × (24 + 1 wide probe) = 150 sent, 151 submitted (the
// verdict prints its own header line inside the window).

// ── Configuration A: a machine WITH a 16550 (QEMU x86, the Pi). The pre-existing law, unchanged. ──
const _: () = assert!(
    tally(150, 150, 151, 151, 0, 0, 0, 0, false).passes(),
    "uart present, every line reached the wire: must PASS"
);
const _: () = assert!(
    tally(150, 150, 151, 149, 0, 0, 0, 2, false).passes(),
    "uart present, two lines still staged: in flight is accounted, must PASS"
);
// THE ORIGINAL DEFECT — `try_lock` failed and the line evaporated with no counter anywhere.
const _: () = assert!(
    !tally(150, 150, 151, 144, 0, 0, 0, 0, false).passes(),
    "uart present, 7 lines vanished uncounted: must FAIL"
);
const _: () = assert!(
    !tally(150, 150, 151, 148, 0, 3, 0, 0, false).passes(),
    "uart present, ring-full loss: must FAIL"
);
const _: () = assert!(
    !tally(150, 150, 151, 151, 0, 0, 1, 0, false).passes(),
    "uart present, a wide line clipped: must FAIL"
);
const _: () = assert!(
    !tally(126, 150, 127, 127, 0, 0, 0, 0, false).passes(),
    "uart present, a worker never finished its burst: must FAIL"
);
// The new clause on this side: lines withheld from a UART that exists and works.
const _: () = assert!(
    !tally(150, 150, 151, 140, 11, 0, 0, 0, false).passes(),
    "uart present but 11 lines were declined anyway: must FAIL"
);

// ── Configuration B: a machine with NO 16550 (the bench rMBP). ──
const _: () = assert!(
    tally(150, 150, 151, 0, 151, 0, 0, 0, true).passes(),
    "uart absent, every line declined and carried by the FTDI mirror: must PASS"
);
// The bench's OBSERVED tally with no fourth term — i.e. exactly what the tree printed before this
// change, scored by the new predicate. It still reads FAIL, and for the right reason: 151 lines
// submitted and nothing accounting for them is a hole, whatever the machine. The fix is the counter,
// not the predicate; if the DECLINED sites were ever removed from `_print`, this is the case that
// would fire.
const _: () = assert!(
    !tally(150, 150, 151, 0, 0, 0, 0, 0, true).passes(),
    "uart absent, 151 submitted and nothing accounted for: must FAIL"
);
const _: () = assert!(
    !tally(150, 150, 151, 0, 147, 0, 0, 0, true).passes(),
    "uart absent, 4 lines fell out of the accounting: must FAIL"
);
// THE LIE THE OLD `drain(|_| {})` TOLD — charging EMITTED for lines that reached nothing. Note that
// this case BALANCES; only the configuration clause catches it, which is why that clause exists.
const _: () = assert!(
    !tally(150, 150, 151, 9, 142, 0, 0, 0, true).passes(),
    "uart absent, 9 lines claim to have reached a 16550 that is not there: must FAIL"
);
const _: () = assert!(
    !tally(150, 150, 151, 0, 148, 3, 0, 0, true).passes(),
    "uart absent, ring-full loss is still loss: must FAIL"
);
const _: () = assert!(
    !tally(150, 150, 151, 0, 151, 0, 1, 0, true).passes(),
    "uart absent, a wide line clipped: must FAIL"
);
const _: () = assert!(
    !tally(126, 150, 127, 0, 127, 0, 0, 0, true).passes(),
    "uart absent, a worker never finished its burst: must FAIL"
);
// Double-counting is a real accounting bug, never a sampling artefact: `submit` runs strictly before
// any outcome for the same line, so `accounted > submitted` cannot happen by timing.
const _: () = assert!(
    !tally(150, 150, 151, 0, 152, 0, 0, 0, true).passes(),
    "uart absent, one line charged to two ledgers: must FAIL"
);
// ───────────────────────────────────────────────────────────── END SERWIT-LAW ───────────────────────

/// One worker's burst. Runs as an ordinary scheduled kernel task on its own core.
pub fn serwit_worker(cpu: usize) {
    while !SERWIT_GO.load(Ordering::Acquire) {
        core::hint::spin_loop();
    }
    for n in 0..SERWIT_BURST {
        serial_println!("[serwit] c={} n={}", cpu, n);
        SERWIT_SENT.fetch_add(1, Ordering::Relaxed);
    }
    // SERWIT-3: the wide line, emitted from inside the same contended window as the burst above.
    serial_println!(
        "[serwit3] c={} width-probe {} SERWIT3-END",
        cpu,
        SERWIT_PAD
    );
    SERWIT_SENT.fetch_add(1, Ordering::Relaxed);
    SERWIT_DONE.fetch_add(1, Ordering::Release);
}

/// Number of workers this fixture wants to run, given the online core count. At least 2 (a single
/// core cannot contend with itself here — `_print` masks interrupts for the whole locked region).
pub fn serwit_worker_count(online: usize) -> usize {
    online.min(6).max(1)
}

/// Open the gate; the workers are already parked on it.
pub fn serwit_release() {
    // SERWIT-3 baselines the truncation counter HERE rather than through `serwit_snapshot`, whose
    // signature belongs to a call site outside this arc's lane.
    SERWIT_TRUNC_BASE.store(TRUNCATED.load(Ordering::Relaxed), Ordering::Relaxed);
    SERWIT_GO.store(true, Ordering::Release);
}

/// True once every spawned worker has finished its burst.
pub fn serwit_all_done(workers: usize) -> bool {
    SERWIT_DONE.load(Ordering::Acquire) as usize >= workers
}

/// The SERWIT-1 verdict, printed by the BSP after the bursts have landed.
///
/// `base_*` are the counter snapshots taken before the workers were released, so the assertion is on
/// the DELTA across the stress window and is unaffected by whatever the rest of the boot printed.
///
/// PASS demands everything in [`SerwitTally::passes`] at once, not merely "no drops": every worker
/// line was submitted (`sent == workers * burst`), nothing was dropped or truncated, the conservation
/// law balances exactly, and the configuration clause for THIS machine's transport holds. A run that
/// lost lines *without* counting them fails the balance clause — which is the clause that would have
/// caught the original defect.
///
/// SERWIT-1D: both wire lines name the transport (`uart16550=present|absent`, `carrier=…`) and the
/// configuration clause that was asserted (`law=…`), because "passed with a balanced ledger over a
/// real UART" and "passed with a balanced ledger over the FTDI cable because there is no UART" are
/// different facts and a reader with only the log must be able to tell them apart.
pub fn serwit_verdict(workers: usize, base_submitted: u64, base_emitted: u64, base_dropped: u64) {
    // Anything still in flight belongs to the window too; drain it by taking the UART once more.
    // A plain `serial_println!` does that as a side effect (the holder drains before it writes).
    serial_println!(
        ":: SERWIT-1: {} cores x {} lines through the contended serial path ::",
        workers,
        SERWIT_BURST
    );

    // `submitted` counts this verdict's own prints too, and `emitted` lags by however many lines are
    // still queued behind this one; the law is stated with every slack made explicit rather than
    // fudged, so `balanced` is a real equality and not a tolerance.
    let t = SerwitTally {
        sent: SERWIT_SENT.load(Ordering::Relaxed),
        // +1: SERWIT-3's wide-line probe, one per worker.
        want: workers as u64 * (SERWIT_BURST + 1),
        submitted: SUBMITTED.load(Ordering::Relaxed) - base_submitted,
        emitted: EMITTED.load(Ordering::Relaxed) - base_emitted,
        declined: DECLINED.load(Ordering::Relaxed) - SERWIT_DECLINED_BASE.load(Ordering::Relaxed),
        dropped: DROPPED.load(Ordering::Relaxed) - base_dropped,
        truncated: TRUNCATED.load(Ordering::Relaxed) - SERWIT_TRUNC_BASE.load(Ordering::Relaxed),
        inflight: in_flight(),
        uart_absent: uart_absent(),
    };
    let staged = STAGED.load(Ordering::Relaxed);
    // SERWIT-1B: how hard the ring actually had to push back. Reported on BOTH verdicts and on purpose:
    // `stalls=0` on a machine that stages nothing (no 16550) and `stalls=N maxspin=M` on one that does
    // are different facts, and a green run that never exercised the backpressure must not read like a
    // green run that did. `maxspin` against `BACKPRESSURE_SPINS` is the margin, on the wire.
    let stalls = STALLED.load(Ordering::Relaxed);
    let maxspin = STALL_SPINS_MAX.load(Ordering::Relaxed);
    let uart = if t.uart_absent { "absent" } else { "present" };
    if t.passes() {
        serial_println!(
            ":: SERWIT-1: contended serial [uart16550={} carrier={} law={}] — {} lines sent (incl. \
             {} wide-line probes at ~{}B), {} deferred to the staging ring, {} back-pressured on a \
             full ring (deepest {} of {} turns), 0 dropped, 0 truncated, accounting balanced \
             (submitted={} emitted={} declined={} inflight={}) -> PASS ::",
            uart,
            t.carrier(),
            t.config_law_name(),
            t.sent,
            workers,
            SERWIT_PAD.len() + 39,
            staged,
            stalls,
            maxspin,
            BACKPRESSURE_SPINS,
            t.submitted,
            t.emitted,
            t.declined,
            t.inflight
        );
    } else {
        serial_println!(
            ":: SERWIT-1: FAIL — uart16550={} carrier={} sent={} (want {}) dropped={} truncated={} \
             submitted={} emitted={} declined={} inflight={} stalls={} maxspin={}/{} balanced={} \
             law({})={} ::",
            uart,
            t.carrier(),
            t.sent,
            t.want,
            t.dropped,
            t.truncated,
            t.submitted,
            t.emitted,
            t.declined,
            t.inflight,
            stalls,
            maxspin,
            BACKPRESSURE_SPINS,
            t.balanced(),
            t.config_law_name(),
            t.config_law()
        );
    }
}

/// Snapshot the counters the verdict differences against.
pub fn serwit_snapshot() -> (u64, u64, u64) {
    // SERWIT-1D's fourth term shares this instant rather than travelling through the return type; see
    // [`SERWIT_DECLINED_BASE`].
    SERWIT_DECLINED_BASE.store(DECLINED.load(Ordering::Relaxed), Ordering::Relaxed);
    (
        SUBMITTED.load(Ordering::Relaxed),
        EMITTED.load(Ordering::Relaxed),
        DROPPED.load(Ordering::Relaxed),
    )
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// SERWIT-2 — THE MIRROR TAPS: the same law, applied to the four taps SERWIT-1 left alone.
// ═════════════════════════════════════════════════════════════════════════════════════════════════
//
// `_print` does not write to one sink, it writes to five. The PRIMARY wire (the 16550) is what
// SERWIT-1 fixed; hanging off the same seam are four MIRRORS, each of which had the identical
// pre-SERWIT shape — `try_lock()`, and on failure the whole formatted line evaporates with no
// counter anywhere:
//
//   * `video::fbcon::_print`            — the on-screen console.
//   * `drivers::xhci::ftdi::mirror`     — the FTDI cable, i.e. the BENCH'S OWN CAPTURE PATH.
//   * `selftest::capture`               — the `tste` boot-verdict replay ring.
//   * `flight_recorder::capture`        — `UNAOS.LOG`.
//
// Crucially those four run OUTSIDE `SERIAL1` and OUTSIDE the interrupt mask (`arch::serial::_print`
// calls them after the locked region), so they are contended by every core at once — including on the
// contended lines the primary wire is busy deferring. They are not a rarer version of the same defect;
// under a multi-core burst they are a WORSE one.
//
// ### Not every tap owes the same thing
//
// A mirror must never be able to stall the primary wire — an inversion where the panel makes the UART
// wait would be worse than the drop it replaces — so `try_lock`-and-never-block stays the rule
// everywhere. What changes is the failure branch, and the right answer differs by tap:
//
//   * **Sinks whose content is evidence** (`ftdi`, `flightrec`, `tste`) must not lose lines at all.
//     Their sinks are cheap (a memcpy into a byte ring, a 42-byte record), so the SERWIT-1 discipline
//     transplants directly: defer into a lock-free [`LineRing`] and let the next holder drain it.
//     `tste`'s ring goes one better and drops its Mutex entirely — a fixed array of fixed records
//     needs only an atomic index claim, so there is no lock left to lose.
//   * **Sinks that are a VIEW** (`fbcon`) stay legitimately lossy. Painting a deferred backlog means
//     glyph work inside the masked, locked critical section that PANEL-DEFER exists to keep short, and
//     the line is on the wire regardless — the panel is the one sink whose loss costs no evidence. So
//     the obligation there is the weaker half of the law: every miss is COUNTED, and announced both on
//     the panel (a `[fbcon] N line(s) missed` marker) and on the wire (see [`mirror_service`]).
//
// ### Why none of this can deadlock, stall or contend a breadcrumb
//
// [`LineRing`] is [`RING`]'s machinery made reusable: three atomics plus per-slot atomics, no Mutex, no
// allocation, no reentrancy into `serial_println!`, every wait bounded. WEDGE-2 / WEDGE-4 write single
// bytes through the arch's raw lock-free UART primitive and enter none of this; SERWIT-2 adds no lock
// they could contend for and REMOVES one (`selftest`'s). The panic path is likewise untouched: every
// tap is still `try_lock`-only, and staging is wait-free apart from a CAS retry.

/// One slot of a [`LineRing`]. Same state machine as [`Slot`], generic over the line length so a tap
/// can size its staging area to its own traffic.
struct MirrorSlot<const LEN: usize> {
    state: AtomicU8,
    len: AtomicU16,
    buf: UnsafeCell<[u8; LEN]>,
}

impl<const LEN: usize> MirrorSlot<LEN> {
    const fn new() -> Self {
        MirrorSlot {
            state: AtomicU8::new(EMPTY),
            len: AtomicU16::new(0),
            buf: UnsafeCell::new([0u8; LEN]),
        }
    }
}

/// A reusable, lock-free, alloc-free staging ring of whole formatted lines — [`RING`]'s shape, exposed
/// so a mirror tap can have its own without a second copy of the reasoning.
///
/// **Caller contract for [`drain`](LineRing::drain):** the caller must hold the tap's sink exclusively,
/// which is what makes the drainer unique. Every tap here drains only while holding the very lock whose
/// contention caused the staging in the first place.
pub struct LineRing<const SLOTS: usize, const LEN: usize> {
    slots: [MirrorSlot<LEN>; SLOTS],
    head: AtomicU64,
    tail: AtomicU64,
}

// SAFETY: identical argument to `Ring`'s — `buf` is touched only by the writer that won the `head`
// claim (slot in `WRITING`) or by the unique drainer once the slot reads `READY` under `Acquire`.
unsafe impl<const SLOTS: usize, const LEN: usize> Sync for LineRing<SLOTS, LEN> {}

impl<const SLOTS: usize, const LEN: usize> LineRing<SLOTS, LEN> {
    pub const fn new() -> Self {
        LineRing {
            slots: [const { MirrorSlot::<LEN>::new() }; SLOTS],
            head: AtomicU64::new(0),
            tail: AtomicU64::new(0),
        }
    }

    /// Lines staged but not yet drained.
    #[inline]
    pub fn in_flight(&self) -> u64 {
        self.head
            .load(Ordering::Acquire)
            .wrapping_sub(self.tail.load(Ordering::Acquire))
    }

    /// Defer one line, reporting the outcome so the caller can charge its own ledger.
    pub fn stage(&self, args: fmt::Arguments) -> Staged {
        let seq = loop {
            let head = self.head.load(Ordering::Acquire);
            let tail = self.tail.load(Ordering::Acquire);
            if head.wrapping_sub(tail) >= SLOTS as u64 {
                return Staged::Full;
            }
            if self
                .head
                .compare_exchange_weak(head, head + 1, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                break head;
            }
            core::hint::spin_loop();
        };
        let slot = &self.slots[(seq % SLOTS as u64) as usize];
        slot.state.store(WRITING, Ordering::Relaxed);
        let mut w = BoundedWriter {
            buf: slot.buf.get() as *mut u8,
            cap: LEN,
            n: 0,
            truncated: false,
        };
        let _ = w.write_fmt(args);
        if w.truncated {
            seal_truncation(w.buf, LEN, &mut w.n);
        }
        slot.len.store(w.n as u16, Ordering::Relaxed);
        slot.state.store(READY, Ordering::Release);
        if w.truncated { Staged::Truncated } else { Staged::Whole }
    }

    /// Emit every staged line, in order, through `emit`. Returns how many lines were emitted. Stops at
    /// the first claimed-but-unpublished slot rather than skipping it, so deferral never reorders the
    /// sink; bounded by `SLOTS` iterations, so a drain can never lengthen a print unboundedly.
    pub fn drain<F: FnMut(&str)>(&self, mut emit: F) -> u64 {
        let mut out = 0u64;
        let mut guard = 0usize;
        loop {
            if guard > SLOTS {
                break;
            }
            guard += 1;
            let tail = self.tail.load(Ordering::Relaxed);
            if tail == self.head.load(Ordering::Acquire) {
                break;
            }
            let slot = &self.slots[(tail % SLOTS as u64) as usize];
            if slot.state.load(Ordering::Acquire) != READY {
                break;
            }
            let n = slot.len.load(Ordering::Relaxed) as usize;
            // SAFETY: the slot is READY, so its writer is finished and released; the caller's sink lock
            // makes this the only reader.
            let full: &[u8; LEN] = unsafe { &*slot.buf.get() };
            let bytes = &full[..n.min(LEN)];
            if let Ok(s) = core::str::from_utf8(bytes) {
                emit(s);
            }
            out += 1;
            slot.state.store(EMPTY, Ordering::Release);
            self.tail.store(tail.wrapping_add(1), Ordering::Release);
        }
        out
    }
}

/// What [`LineRing::stage`] did with a line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Staged {
    /// Deferred intact.
    Whole,
    /// Deferred, but it did not fit `LEN` — sealed with [`TRUNCATION_MARK`]. The tap counts it as a
    /// tear, which is announced like a drop: a short line is a corrupted line, not a delivered one.
    Truncated,
    /// The ring was full; the line is genuinely lost and the caller must count it.
    Full,
}

/// [`SlotWriter`]'s length-generic twin: format into a caller-owned buffer, truncating at a UTF-8 char
/// boundary rather than splitting a multi-byte sequence.
pub struct BoundedWriter {
    pub buf: *mut u8,
    pub cap: usize,
    pub n: usize,
    pub truncated: bool,
}

impl Write for BoundedWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let room = self.cap - self.n;
        let take = if bytes.len() <= room {
            bytes.len()
        } else {
            self.truncated = true;
            let mut k = room;
            while k > 0 && (bytes[k] & 0xC0) == 0x80 {
                k -= 1;
            }
            k
        };
        if take > 0 {
            // SAFETY: the caller owns `buf` for `cap` bytes and `self.n + take <= cap` by construction.
            unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), self.buf.add(self.n), take) };
            self.n += take;
        }
        Ok(())
    }
}

/// One mirror tap's ledger. The conservation law each tap must satisfy is
///
/// ```text
///     submitted == absorbed + dropped + suppressed + in_flight
/// ```
///
/// where `suppressed` is a line the tap DECLINED by policy (the GUI owns the panel, quiet-panel is in
/// force, the console is not up yet). Separating "declined on purpose" from "lost" is the whole point:
/// lumping them would make a silently-lossy tap indistinguishable from a correctly-quiet one, which is
/// the exact ambiguity SERWIT-1 removed from the primary wire.
pub struct TapCounters {
    /// Lines handed to this tap.
    pub submitted: AtomicU64,
    /// Lines that reached the tap's sink (directly or drained from its staging ring).
    pub absorbed: AtomicU64,
    /// Lines that took the deferred path (diagnostic — a deferred line is not a lost one).
    pub staged: AtomicU64,
    /// Lines genuinely lost. Must read 0 on an evidence tap.
    pub dropped: AtomicU64,
    /// Lines the tap declined by policy. Not loss.
    pub suppressed: AtomicU64,
    /// Lines that reached the sink only in part (a mid-line contention tear on the panel).
    pub torn: AtomicU64,
    /// Loss not yet announced on the wire; swapped to 0 by the announcement.
    pending: AtomicU32,
    /// TAPSMAX — `arch::now_cycles()` at this tap's [`submit`](TapCounters::submit); `0` = no span
    /// open. See [`TapCounters::charge_span`] for why one cell is enough.
    span_t0: AtomicU64,
    /// TAPSMAX — cycles this tap spent, summed over the `[sertx]` census span.
    cost_sum: AtomicU64,
    /// TAPSMAX — this tap's LONGEST single span, in cycles. **The field the arc is about**: a dark
    /// window is a maximum, and `[sertx] taps_us_max=` is one number over four taps, which cannot
    /// name a suspect.
    cost_max: AtomicU64,
}

impl TapCounters {
    pub const fn new() -> Self {
        TapCounters {
            submitted: AtomicU64::new(0),
            absorbed: AtomicU64::new(0),
            staged: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            suppressed: AtomicU64::new(0),
            torn: AtomicU64::new(0),
            pending: AtomicU32::new(0),
            span_t0: AtomicU64::new(0),
            cost_sum: AtomicU64::new(0),
            cost_max: AtomicU64::new(0),
        }
    }
    /// TAPSMAX — close the span [`submit`](TapCounters::submit) opened and charge it to THIS tap.
    ///
    /// The seam is the ledger the taps already keep, and that is what makes the census possible at
    /// all without touching a foreign file: every tap opens with `submit()` and leaves through
    /// exactly one terminal outcome (`absorb` / `suppress` / `drop_line` / `note_staged`), which is
    /// the SERWIT-2 conservation law restated as a stopwatch. Two of the ledger's methods are
    /// deliberately NOT closers: `absorb_n`, which accounts a batch drained in a LATER print's
    /// context whose own span the `note_staged` that deferred it already closed; and `tear`, which
    /// is never a line's terminal outcome — see its own note.
    ///
    /// **ONE CELL, AND INTERFERENCE IS ONE-SIDED.** Two cores can be inside the same tap at once, so
    /// the later `submit()` overwrites the earlier core's `t0`. The `swap` then gives the FIRST
    /// closer the LATER stamp — a shorter span than really elapsed — and the second closer finds `0`
    /// and charges nothing. So contention can only make this reading SMALLER: it can hide a long tap
    /// on an unlucky sample and can never invent one, which is the same one-sidedness DRAINCAP's
    /// clauses are built on (a gate that cannot false-fail beats one that cannot false-pass). A
    /// per-core cell would cost a CPU-id read on the print path for a number that is a high-water
    /// mark over thousands of prints.
    ///
    /// The `>> 40` guard discards a torn sample rather than letting it become the maximum: 2^40
    /// cycles is ~7 minutes at 2.4 GHz, so nothing it rejects could be a tap, and an unsynchronised
    /// TSC across cores under TCG is exactly the way `now() - t0` goes backwards.
    #[inline]
    fn charge_span(&self) {
        let t0 = self.span_t0.swap(0, Ordering::Relaxed);
        if t0 == 0 {
            return;
        }
        let d = crate::arch::now_cycles().wrapping_sub(t0);
        if d >> 40 != 0 {
            return;
        }
        self.cost_sum.fetch_add(d, Ordering::Relaxed);
        self.cost_max.fetch_max(d, Ordering::Relaxed);
    }
    /// TAPSMAX — drain this tap's cost cells as a SPAN, matching `tx_take`'s discipline: `(max, sum)`
    /// in cycles, both zeroed so the next `[sertx]` rollup reports its own ten seconds.
    fn take_cost(&self) -> (u64, u64) {
        (
            self.cost_max.swap(0, Ordering::Relaxed),
            self.cost_sum.swap(0, Ordering::Relaxed),
        )
    }
    #[inline]
    pub fn submit(&self) {
        self.submitted.fetch_add(1, Ordering::Relaxed);
        // TAPSMAX — open this tap's span. `| 1` keeps the stamp non-zero so `0` can mean "no span
        // open" without a second atomic; it can only move `t0` one cycle LATER, i.e. shorten the
        // reading, which is the polarity `charge_span` requires of every approximation here.
        self.span_t0
            .store(crate::arch::now_cycles() | 1, Ordering::Relaxed);
    }
    #[inline]
    pub fn absorb(&self) {
        self.absorbed.fetch_add(1, Ordering::Relaxed);
        self.charge_span();
    }
    /// Account for a whole drained batch at once.
    #[inline]
    pub fn absorb_n(&self, n: u64) {
        if n > 0 {
            self.absorbed.fetch_add(n, Ordering::Relaxed);
        }
    }
    #[inline]
    pub fn note_staged(&self) {
        self.staged.fetch_add(1, Ordering::Relaxed);
        self.charge_span();
    }
    #[inline]
    pub fn suppress(&self) {
        self.suppressed.fetch_add(1, Ordering::Relaxed);
        self.charge_span();
    }
    /// One line lost. Counted twice on purpose: cumulatively, and as un-announced.
    #[inline]
    pub fn drop_line(&self) {
        self.dropped.fetch_add(1, Ordering::Relaxed);
        self.pending.fetch_add(1, Ordering::Relaxed);
        self.charge_span();
    }
    /// One line that reached the sink truncated. Announced like a drop, counted apart from one.
    #[inline]
    pub fn tear(&self) {
        self.torn.fetch_add(1, Ordering::Relaxed);
        self.pending.fetch_add(1, Ordering::Relaxed);
        // TAPSMAX — deliberately NOT a span closer, at any of its three call sites. `tear` is never a
        // line's terminal outcome: on ftdi and flightrec it FOLLOWS the `note_staged` that already
        // closed the span, and on fbcon it PRECEDES the `absorb` that will — a mid-line tear is
        // charged from inside `PanelSink::flush`, with the rest of the line still to paint. Closing
        // here would end fbcon's span mid-line and hand its `absorb` an empty cell, under-measuring
        // exactly the tap this census exists to size.
    }
    /// Losses not yet announced, taken.
    #[inline]
    pub fn take_pending(&self) -> u32 {
        self.pending.swap(0, Ordering::Relaxed)
    }
    fn tally(&self) -> (u64, u64, u64, u64, u64, u64) {
        (
            self.submitted.load(Ordering::Relaxed),
            self.absorbed.load(Ordering::Relaxed),
            self.staged.load(Ordering::Relaxed),
            self.dropped.load(Ordering::Relaxed),
            self.suppressed.load(Ordering::Relaxed),
            self.torn.load(Ordering::Relaxed),
        )
    }
}

/// The on-screen console mirror (legitimately lossy — counted, never staged).
pub static TAP_FBCON: TapCounters = TapCounters::new();
/// The FTDI console capture — the bench's own capture path. Staged; must not lose lines.
pub static TAP_FTDI: TapCounters = TapCounters::new();
/// The `tste` boot-verdict replay ring. Lock-free; must not lose records.
pub static TAP_TSTE: TapCounters = TapCounters::new();
/// The `UNAOS.LOG` flight recorder. Staged; must not lose lines.
pub static TAP_FLIGHTREC: TapCounters = TapCounters::new();

/// Lines each tap has in flight, supplied by the tap (only it knows the shape of its staging).
fn tap_inflight(name: &str) -> u64 {
    match name {
        "ftdi" => crate::drivers::xhci::ftdi::staged_in_flight(),
        "flightrec" => crate::boot_ring::staged_in_flight(),
        // FLIGHTRING (B400): the recorder's ring is arch-neutral now (`boot_ring.rs`); both arches stage into it.
        _ => 0,
    }
}

fn taps() -> [(&'static str, &'static TapCounters); 4] {
    [
        ("fbcon", &TAP_FBCON),
        ("ftdi", &TAP_FTDI),
        ("tste", &TAP_TSTE),
        ("flightrec", &TAP_FLIGHTREC),
    ]
}

/// TAPSMAX — take all four taps' cost cells as ONE `[sertx]` span, in [`taps()`]' order:
/// `[(max, sum); 4]` in cycles for fbcon, ftdi, tste, flightrec.
///
/// Drained here and nowhere else, so the per-tap pair and the `taps_us=`/`taps_us_max=` pair beside
/// it on the same line always describe the same ten seconds. They are measured at DIFFERENT seams
/// and will not add up exactly, and that is the honest shape rather than a defect: `taps_us` is the
/// arch's single `now_cycles()` bracket around the whole tap block (it therefore also carries the
/// call overhead and any tap that is not one of these four), while `tap_sum` is the four taps'
/// own submit-to-outcome spans, each a lower bound under contention. `tap_sum > taps_us` cannot
/// happen on a quiet console and means cores overlapped in the block; `taps_us - tap_sum` is the
/// unattributed remainder and a reader should treat a LARGE one as "the block, not a tap".
fn tap_cost_take() -> [(u64, u64); 4] {
    let mut out = [(0u64, 0u64); 4];
    for (i, (_, t)) in taps().into_iter().enumerate() {
        out[i] = t.take_cost();
    }
    out
}

/// SERWIT-2 — announce any un-announced mirror loss on the WIRE, and emit the verdict once.
///
/// **Call from an IF=1, unlocked, non-print context only** (it prints, so calling it from inside a tap
/// would recurse through `_print`). The mirrors' own channels announce independently — the FTDI ring
/// injects its marker into the cable stream, the panel paints one, `UNAOS.LOG` carries its byte-drop
/// note, `tste` prints its ring-full count — because a tap's own reader is the one who needs to know
/// its tap lied. This is the wire's copy of the same news, for the reader who only has the log.
///
/// Self-rate-limiting: `take_pending` clears the counter, so a tap that is not losing lines prints
/// nothing at all and a tap that is prints once per burst, never once per line.
pub fn mirror_service() {
    for (name, t) in taps() {
        if t.take_pending() > 0 && crate::census::on(crate::census::MIRROR) { // QUIETBOOT (R80): the loss is still counted (`dropped=`), the announcement is a census.
            serial_println!(
                "[mirror] {}: {} line(s) dropped, {} truncated since boot (sink contended or full)",
                name,
                t.dropped.load(Ordering::Relaxed),
                t.torn.load(Ordering::Relaxed)
            );
        }
    }
    serwit2_arm(); crate::serial_line::census_poll(); crate::stacks::poll(); crate::boot_ring::arm_once(); #[cfg(feature = "logts")] crate::logts::probe_poll(); // BOOTVERDICTS2 (rmbp-ledger B616): the `[logts] source=… advancing=` probe, once per civil anchor. LINE-NEUTRAL append, before this comment.
    // SO29/DRAINCAP — the drain-cap fixture, one-shot, riding this poll for the same reason the
    // SERWIT-2 verdict does: `mirror_service`'s stated contract is IRQs unmasked, no locks held, not
    // a print context, and it is reached on BOTH arches (x86 via `flight_recorder::service`'s first
    // statement, aarch64 via the BSP main loop and `pump_usb_into_gui` on baremetal). Placed AFTER the
    // verdict so the fixture's own traffic cannot move the tap tallies that verdict snapshots.
    tx_rollup(); #[cfg(feature = "witness")] draincap_selftest(); // SERIALTX (B154) — the `[sertx]` transmit-cost rollup, self-cadenced at `SERTX_PERIOD_MS` and UNCONDITIONAL, because the images that produce dark windows are built witness-FREE (LAWS §5's default-quiet polarity rule). Placed AFTER `mirror_verdict_once` so its own print cannot move the tap tallies that verdict snapshots, and BEFORE the witness fixtures so the first span it reports is the boot's and not a fixture's. ⚠ LINE-NEUTRAL append, before the line's first `//`; the body is a FILE-TAIL append.
    // SERWIT-1B PARITY — the shared contended-producer policy, exercised on whichever arch is
    // running. Same one-shot call site and same contract as the two fixtures above it.
    #[cfg(feature = "witness")] backpressure_selftest();
    // PWRDRAIN (SO31 part 3) — the power-verb full drain. Same one-shot call site and same contract;
    // it is last because it deliberately fills the ring to SLOTS and then empties it completely, and
    // a fixture that leaves the ring as it found it should not do so before one that reads it.
    #[cfg(feature = "witness")] pwrdrain_selftest(); #[cfg(all(target_arch = "x86_64", feature = "witness"))] s5drain_selftest(); #[cfg(all(target_arch = "x86_64", feature = "witness"))] sinkdrain_selftest(); #[cfg(feature = "witness")] serwire_selftest(); #[cfg(all(target_arch = "x86_64", feature = "witness"))] sertx_selftest(); residual_drain(); // S5DRAIN (trunk queue §5, 2026-09-12) — PWRDRAIN's twin for the x86 route that does NOT go through `power.rs`: `video/crystal.rs`'s Shut Down and `video/instgui.rs` call `arch::acpi_power::poweroff()` directly. x86-only because the defect is: on aarch64 the desktop's Shut Down is `power::crystal_shutdown`, which has drained since SO31. Last, and after PWRDRAIN, for PWRDRAIN's own stated reason — it fills the ring to SLOTS and empties it again, so it must not run before a fixture that reads the ring. SINKDRAIN (2026-09-15) joins this same physical line for the same reason and runs LAST of all: it fills and empties the ring like the two above it AND then reads the FTDI mirror ring's tail, so anything after it would be measuring that fixture's own traffic. ⚠ LINE-NEUTRAL append; both bodies are FILE-TAIL appends, so no `panic::Location` in this file moves.  SERWIRE (SO45) appended AFTER sinkdrain and running LAST OF ALL. Both fixtures claim the last slot; the tie is settled by their own stated reasons, not by arrival order. SINKDRAIN must have nothing after it because it reads the FTDI mirror ring's TAIL, so a later fixture would measure sinkdrain's own traffic — but SERWIRE ZEROES ITS ODOMETER ON ENTRY, opening a fresh span that inherits none of that traffic. The reverse order is the one that breaks: sinkdrain after serwire would be measured against the span serwire opened, which serwire's own comment forbids. ⚠ LINE-NEUTRAL append, before the line's first `//`; the body is a FILE-TAIL append.  SERIALTX (B154) appended after SERWIRE and running LAST OF ALL, by the same settlement: it fills and empties the ring like the three above it, it ZEROES ITS OWN CENSUS SPAN ON ENTRY so it inherits none of their traffic, and it reads no other ring's tail — so it is the only one of the four that nothing after it could be required to avoid, and it is the only one that nothing before it can perturb. x86_64 because the property it asserts (a `_print` emits ZERO bytes behind the mask) is implemented on that arch only; asserting it on aarch64 would REQUIRE A LIMITATION, which LAWS §5 calls upside down, and that arch's evidence is the `[sertx]` census line instead.  `residual_drain()` is LAST OF ALL and is NOT a fixture: it is the main loop's flush of the staging ring, and it goes after everything so that whatever this poll printed — the `[mirror]` markers, the SERWIT-2 verdict, the `[sertx]` rollup, every fixture verdict — is on the wire before the poll returns. ⚠ LINE-NEUTRAL append, before the line's first `//`; both bodies are FILE-TAIL appends.
}

/// One-shot: has the SERWIT-2 verdict been emitted yet?
static MIRROR_VERDICT_DONE: AtomicBool = AtomicBool::new(false);

/// THE SAMPLING WINDOW, stated rather than fudged.
///
/// The tap ledgers are six independent atomics; there is no lock-free way to read them as one instant,
/// and taking a seqlock over them would put a lock on the print path — the one thing this whole arc
/// forbids. So a snapshot taken while another core is between its `submit()` and its outcome shows that
/// line as neither absorbed nor dropped nor suppressed nor in flight. **At most one such line can exist
/// per core**, because a core is inside exactly one `_print` at a time and the taps do not recurse.
///
/// 64 is therefore not a tolerance, it is the ceiling on the number of cores this kernel brings up. The
/// distinction that matters: a sampling artefact is bounded by the core count and disappears on the next
/// sample; a genuine accounting hole — the defect this fixture exists to catch — grows without bound
/// with traffic and would blow straight past this ceiling on any real boot. A single silently-dropping
/// tap on the pre-fix tree lost 87.5% of a 72-line burst.
const MIRROR_WINDOW: u64 = 64;

/// The SERWIT-2 verdict, emitted once from the first [`mirror_service`] poll — i.e. on entry to the
/// main loop, after the boot fixtures (SERWIT-1's own multi-core burst included) have run through all
/// four taps under real contention.
///
/// PASS demands, for every tap, that the conservation law balances — no line is unaccounted for — AND
/// that the three EVIDENCE taps lost nothing. `fbcon`'s misses are reported but are not fatal: the
/// panel is a view, the line is on the wire regardless, and the property being proven for it is that a
/// miss is visible rather than that it never happens.
fn mirror_verdict_once() {
    if MIRROR_VERDICT_DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    // Snapshot BEFORE printing: the verdict's own lines go through these very taps.
    let mut balanced = true;
    let mut evidence_lost = 0u64;
    let mut snap: [(&'static str, (u64, u64, u64, u64, u64, u64), u64, u64); 4] =
        [("", (0, 0, 0, 0, 0, 0), 0, 0); 4];
    for (i, (name, t)) in taps().into_iter().enumerate() {
        let tally = t.tally();
        let inflight = tap_inflight(name);
        let (submitted, absorbed, _staged, dropped, suppressed, _torn) = tally;
        let accounted = absorbed + dropped + suppressed + inflight;
        // `accounted > submitted` means a line was counted twice — a real accounting bug, never a
        // sampling artefact, because `submit` runs strictly before any outcome for the same line.
        let gap = submitted.wrapping_sub(accounted);
        if accounted > submitted || gap > MIRROR_WINDOW {
            balanced = false;
        }
        snap[i] = (name, tally, inflight, gap);
        if name != "fbcon" {
            evidence_lost += dropped;
        }
    }
    for (name, (submitted, absorbed, staged, dropped, suppressed, torn), inflight, gap) in snap {
        serial_println!(
            ":: SERWIT-2 tap {}: submitted={} absorbed={} staged={} dropped={} suppressed={} torn={} inflight={} in_progress={} ::",
            name, submitted, absorbed, staged, dropped, suppressed, torn, inflight, gap
        );
    }
    if balanced && evidence_lost == 0 {
        serial_println!(
            ":: SERWIT-2: mirror taps — every line accounted for on all 4 taps, 0 lost on the 3 \
             evidence taps (ftdi/tste/flightrec) -> PASS ::"
        );
    } else {
        serial_println!(
            ":: SERWIT-2: FAIL — balanced={} evidence_lost={} ::",
            balanced,
            evidence_lost
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// DRAINCAP — the fixture for [`DRAIN_BYTE_BUDGET`]: one drain never pays more than a frame of UART,
// and the remainder is DEFERRED, never lost.
// ═════════════════════════════════════════════════════════════════════════════════════════════════
//
// ### What it asserts, and why in these terms
// SO29's finding is arithmetic on BYTES, so the fixture measures bytes. It fills the staging ring to
// [`SLOTS`], takes ONE capped drain, and asserts that drain paid no more than
// `DRAIN_BYTE_BUDGET + <one line>`; then it takes an uncapped drain and asserts the remainder came out
// there, with `DROPPED` unmoved. Those two together are the whole contract: **bounded, and lossless**.
//
// ### Why it does not measure microseconds
// It runs under TCG, where a wall-clock reading of a UART write is a fact about the host's load and
// not about the machine. Bytes are the invariant; SO29's own conversion (86.8 us/B at 115200 8N1)
// turns them into time at the bench, and the gate's job is to hold the byte count, not to re-measure
// QEMU. `260 B x 86.8 us = 22.6 ms` against `4352 B x 86.8 us = 377.8 ms` is the claim, and the fixture
// pins the 260.
//
// ### Why every PASS clause is ONE-SIDED
// This fixture uses the LIVE ring, because the live ring is the thing under test — a private
// [`LineRing`] would test a copy of the code, which is the failure `docs/dev/LAWS.md` §5 names ("a
// re-derivation launders provenance"). The price is that another core can win the UART between the two
// drains and take lines the fixture staged. So every clause is chosen to be one-sided: interference can
// only make `paid` SMALLER and `drained_capped` FEWER, i.e. it can hide a regression on an unlucky run
// but can never invent one. A gate that cannot false-fail is worth more here than one that cannot
// false-pass, because the second kind gets deleted the week it flakes (LAWS §5, "wrong-strict is worse
// than wrong-lenient").
//
// ### The go-red
// Remove the budget — `drain_capped` calling `drain_into(.., usize::MAX)` — and the filler fill drains
// whole in one pass: `paid = 4352`, `drained_capped = 64`. Both the byte clause (4352 > 260) and the
// cap-took-effect clause (64 < 64 is false) fire. Quoted in the commit.

// ── WITNESS-GATING (trunk queue §5, 2026-09-12, SERDRAIN) — an instrument costs UART, so it rides ──
// ── the knob every other fixture in this tree rides                                              ──
//
// `draincap_selftest`, `backpressure_selftest` and `pwrdrain_selftest` each fill the LIVE ring to
// [`SLOTS`] once per boot, and none of them was gated on anything. `mirror_service` runs on every
// image, so a witness-FREE flight image — the polarity every media command ships (`docs/dev/LAWS.md`
// §5, orin 20) — paid for three instruments it carried no other witness for. SO30 is this same defect
// one layer up: one `[wc-d]` line spent ~36 % of a boot's whole UART budget. MEASURED, at 115200 8N1
// = 11 520 B/s = 86.8 us/B, from the x86 witness capture (`awk` over `target/serial.log`):
//
//     draincap    64 x 68 B fill = 4 352 B  + 310 B verdict
//     bpress      64 x 66 B fill = 4 224 B  +  68 B probe + 374 B verdict
//     pwrdrain    64 x 68 B fill = 4 352 B  +  46 B `ring drained` witness + 417 B verdict
//     ------------------------------------------------------------------------------------
//     14 143 B per boot = 1.228 s of wire, on an image with no witness to spend it on
//
// All three are now `#[cfg(feature = "witness")]` — on the function AND on the `mirror_service` call
// site — and so is everything that exists only to serve them: [`DRAINCAP_PAD`], `DRAINCAP_LINE_B`,
// `DRAINCAP_BOUND_B`, `BPRESS_PROBE`, `draincap_wire` and the three one-shot `…_DONE` statics.
// `s5drain_selftest` was born gated.
//
// WHAT IS NOT GATED, and must not be. The `const _: () = assert!(…)` truth tables —
// `drain_may_continue`'s five rows, `defer_policy`'s six, [`PWRDRAIN_LINE_LEN`]'s two and
// `S5DRAIN_LINE_LEN`'s two — stay in EVERY build of BOTH arches. They emit not one byte of code, they
// are the go-red that fires before anything boots, and a compile-time proof that only runs in the
// configuration nobody ships is exactly the polarity trap LAWS §5 names. The transport itself is
// untouched: [`power_drain`], [`drain_capped`], [`defer_contended`] and the ring are not instruments,
// they are the wire — `power_drain`'s `ring drained` witness is the control that must SURVIVE this
// gating, and a build where it went to zero too would be broken, not smaller.

/// Exactly 68 bytes with its newline — SO29's measured witness-line width, so the fixture's arithmetic
/// is the ledger's arithmetic and not a new one. `"[draincap] fill NN "` is 19 bytes, the pad is 48,
/// the newline is 1.
#[cfg(feature = "witness")]
const DRAINCAP_PAD: &str = "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF";
/// The filler line's width in bytes, including the newline. 19 + 48 + 1.
#[cfg(feature = "witness")]
const DRAINCAP_LINE_B: usize = 68;
/// One capped drain's ceiling: the budget, plus the one line that may straddle it. See
/// [`DRAIN_BYTE_BUDGET`]'s "the bound this actually gives".
#[cfg(feature = "witness")]
const DRAINCAP_BOUND_B: usize = DRAIN_BYTE_BUDGET + DRAINCAP_LINE_B;

#[cfg(feature = "witness")]
static DRAINCAP_DONE: AtomicBool = AtomicBool::new(false);

/// The arch's raw, lock-free, bounded UART writer — the same primitive the panic path and the WEDGE
/// breadcrumbs use. The fixture writes its drained lines through this rather than through `_print`,
/// because `_print` would drain the ring itself and there would be nothing left to measure.
#[inline]
#[cfg(feature = "witness")]
fn draincap_wire(s: &str) {
    crate::arch::serial::raw_write_str(s);
}

/// DRAINCAP, once per boot. Called from [`mirror_service`].
#[cfg(feature = "witness")]
fn draincap_selftest() { if crate::tests::defer_polled("draincap", draincap_body, &DRAINCAP_DONE) { return; } draincap_body() } #[cfg(feature = "witness")] fn draincap_body() { // BOOTVERDICTS2 (rmbp-ledger B616, R80): the poll registers `tests draincap` and returns; the body runs when `tests` runs it (and from this poll, once, under `tests-at-boot`). LINE-NEUTRAL fold onto the signature line, before its first `//`: the body keeps its lines.
    if DRAINCAP_DONE.swap(true, Ordering::Relaxed) && cfg!(feature = "tests-at-boot") {
        return;
    }
    if uart_absent() {
        // SERWIT-1D's machine: nothing is ever staged (nobody would drain it) and `EMITTED` must stay
        // 0, so a fixture that filled the ring and charged `EMITTED` would break that configuration's
        // own law. The cap is still compiled and its truth table still ran at `./arroyo check`.
        serial_println!(
            ":: DRAINCAP: SKIP — no 16550 on this machine, nothing is ever staged (SERWIT-1D); \
             budget={} B still compiled and its truth table still asserted ::",
            DRAIN_BYTE_BUDGET
        );
        return;
    }

    let base_dropped = DROPPED.load(Ordering::Relaxed);

    // Empty the ring FIRST, uncapped. Now that `_print` drains with a budget the ring legitimately
    // carries residue, and a fill that started on a part-full ring would leave `filled` too small for
    // the cap clause to mean anything. This is also the only uncapped drain in the fixture's own
    // fill path, so it cannot be confused with the measurement below.
    drain(draincap_wire);

    // Fill the ring. `note_submitted` on each line that actually landed, so the conservation law covers
    // them: these lines are staged directly rather than through `_print`, and a line that charges
    // `EMITTED` without a matching `SUBMITTED` is exactly the accounting lie SERWIT-1D closed. A failed
    // stage is NOT counted as a drop — the fixture simply stops filling; it never manufactures loss.
    let mut filled = 0u64;
    for i in 0..SLOTS {
        if try_stage(format_args!("[draincap] fill {:02} {}\n", i, DRAINCAP_PAD)) {
            note_submitted();
            filled += 1;
        } else {
            break;
        }
    }

    // ONE capped drain — the measurement.
    let mut paid = 0usize;
    let mut capped_lines = 0u64;
    drain_capped(|s| {
        paid += s.len();
        capped_lines += 1;
        draincap_wire(s);
    });

    // The remainder, uncapped: this is the "it rides the next print" half, done here explicitly so the
    // fixture leaves the ring exactly as it found it.
    let mut rest = 0usize;
    let mut rest_lines = 0u64;
    drain(|s| {
        rest += s.len();
        rest_lines += 1;
        draincap_wire(s);
    });

    let lost = DROPPED.load(Ordering::Relaxed) - base_dropped;
    let bounded = paid <= DRAINCAP_BOUND_B;
    let capped = capped_lines < filled;
    // `filled >= 8` is the clause that keeps the cap clause honest rather than a tautology: with the
    // budget at 192 B and 68 B lines a capped drain takes 3, so the fill must be comfortably deeper
    // than 3 for `capped_lines < filled` to be evidence. A fill shorter than that means another core
    // beat the fixture to the ring, and the run says so instead of passing on a technicality.
    let pass = filled >= 8 && bounded && capped && lost == 0;

    if pass {
        serial_println!(
            ":: DRAINCAP: one drain is bounded by BYTES — staged {} x {} B, the capped drain paid {} B \
             in {} line(s) (budget {} B, ceiling {} B = budget + one line), the remaining {} line(s) / \
             {} B rode the next drain, 0 lost. Uncapped this ring is {} B = {} us of IRQ-masked UART at \
             86.8 us/B (SO29) -> PASS ::",
            filled,
            DRAINCAP_LINE_B,
            paid,
            capped_lines,
            DRAIN_BYTE_BUDGET,
            DRAINCAP_BOUND_B,
            rest_lines,
            rest,
            filled as usize * DRAINCAP_LINE_B,
            filled as usize * DRAINCAP_LINE_B * 868 / 10
        );
    } else {
        serial_println!(
            ":: DRAINCAP: FAIL — filled={} capped_paid={}B (ceiling {}B) capped_lines={} rest_lines={} \
             rest={}B dropped={} bounded={} capped={} ::",
            filled,
            paid,
            DRAINCAP_BOUND_B,
            capped_lines,
            rest_lines,
            rest,
            lost,
            bounded,
            capped
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// SERWIT-1B PARITY — the fixture for [`defer_policy`]: a contended producer on a FULL ring
// back-pressures and then defers. It never drops on the first turn, on either arch.
// ═════════════════════════════════════════════════════════════════════════════════════════════════
//
// ### What it exercises
// The live ring and the live policy, in the order `_print` runs them: fill the ring to [`SLOTS`], then
// take three turns of [`defer_contended`] with one capped drain in the middle. The drain is the
// fixture standing in for "the producer won the UART and became the consumer" — SERWIT-1B's *it waits
// by working*, which is the property that keeps the retry from livelocking at the tail of a burst.
//
//     turn 1   ring full, bound not reached   ->  Retry   (spins 1)
//     turn 2   ring full, bound not reached   ->  Retry   (spins 2)
//     [one capped drain: room appears]
//     turn 3   room                           ->  Staged  (spins still 2)
//
// **Nothing is lost, and that is deliberate.** The `Lost` leg is NOT exercised at runtime: firing it
// would leave `DROPPED` non-zero and `[serial] dropped 1 lines` on the wire of a HEALTHY boot, and
// `docs/dev/LAWS.md` §5 is explicit that a permanently-non-zero instrument is camouflage for a real
// one. The `Lost` rows are asserted by the compiler instead, in [`defer_policy`]'s truth table, which
// is where the go-red paths of this module's predicates have always lived.
//
// ### The go-red
// Two, on purpose, because they fail at different stages:
//   * COMPILE — flip `defer_policy`'s `Retry` arm to `Defer::Lost` and the truth table's row 2 refuses
//     to compile ("THE aarch64 DEFECT: a full ring on the first turn must back-pressure, never drop").
//     `./arroyo check` goes red on both arches; nothing boots.
//   * RUNTIME — add `note_dropped()` to `defer_contended`'s `Retry` arm (a retried line counted as a
//     lost one). It compiles; the fixture reads `dropped=2` and prints `-> FAIL`, which
//     `FAULT_PATTERNS` (`FAIL — `) turns into a non-zero exit from `./arroyo test-arm`.
//
// ### Why this proves the ARCH and not just the function
// Because `stage()` is deleted. There is no other spelling of the contended path left in the tree, so
// aarch64's `_print` either calls [`defer_contended`] or does not compile. The fixture proves the
// policy; the compiler proves the call.

#[cfg(feature = "witness")]
static BACKPRESSURE_DONE: AtomicBool = AtomicBool::new(false);

/// The probe line the fixture pushes through the contended path. 68 bytes with its newline, the same
/// width [`DRAINCAP_PAD`] uses, so both fixtures speak SO29's arithmetic.
#[cfg(feature = "witness")]
const BPRESS_PROBE: &str =
    "[bpress] probe 0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123\n";

/// SERWIT-1B PARITY, once per boot. Called from [`mirror_service`].
#[cfg(feature = "witness")]
fn backpressure_selftest() { if crate::tests::defer_polled("serwit1b", backpressure_body, &BACKPRESSURE_DONE) { return; } backpressure_body() } #[cfg(feature = "witness")] fn backpressure_body() { // BOOTVERDICTS2 (rmbp-ledger B616, R80): the poll registers `tests serwit1b` and returns; the body runs when `tests` runs it (and from this poll, once, under `tests-at-boot`). LINE-NEUTRAL fold onto the signature line, before its first `//`: the body keeps its lines.
    if BACKPRESSURE_DONE.swap(true, Ordering::Relaxed) && cfg!(feature = "tests-at-boot") {
        return;
    }
    if uart_absent() {
        // SERWIT-1D's machine never stages at all — `_print` takes the DECLINED branch BEFORE the
        // contended path, deliberately, so it never back-pressures against a ring with no consumer.
        // There is nothing here to exercise; the truth table still ran at `./arroyo check`.
        serial_println!(
            ":: SERWIT-1B: SKIP — no 16550 on this machine, the contended path is DECLINED before it \
             is reached (SERWIT-1D); the policy truth table is asserted at compile time ::"
        );
        return;
    }

    let base_dropped = DROPPED.load(Ordering::Relaxed);
    drain(draincap_wire);

    let mut filled = 0u64;
    for i in 0..SLOTS {
        if try_stage(format_args!("[bpress] fill {:02} {}\n", i, DRAINCAP_PAD)) {
            note_submitted();
            filled += 1;
        } else {
            break;
        }
    }

    // The probe takes the contended path. `note_submitted` once: the first two turns stage nothing —
    // that is the whole point — and the third is the one that lands.
    note_submitted();
    let mut spins: u32 = 0;
    let t1 = defer_contended(format_args!("{}", BPRESS_PROBE), &mut spins);
    let t2 = defer_contended(format_args!("{}", BPRESS_PROBE), &mut spins);
    // "It waits by working": the stalled producer wins the UART and becomes the consumer. One capped
    // drain is exactly what `_print`'s next turn would do, so this is the real sequence and not a
    // simulation of it.
    let mut freed = 0u64;
    drain_capped(|s| {
        freed += 1;
        draincap_wire(s);
    });
    let t3 = defer_contended(format_args!("{}", BPRESS_PROBE), &mut spins);

    // Empty the ring so the fixture leaves it as it found it; the probe goes out here.
    let mut rest = 0u64;
    drain(|s| {
        rest += 1;
        draincap_wire(s);
    });

    let lost = DROPPED.load(Ordering::Relaxed) - base_dropped;
    let backpressured = matches!(t1, Defer::Retry) && matches!(t2, Defer::Retry);
    let deferred = matches!(t3, Defer::Staged);
    let pass = filled >= 8 && backpressured && deferred && spins == 2 && lost == 0;

    if pass {
        serial_println!(
            ":: SERWIT-1B: the contended producer BACK-PRESSURES, it does not drop — ring filled to {} \
             line(s), 2 turns on a full ring returned Retry (spins={} of {}), one capped drain freed {} \
             slot(s), the next turn DEFERRED the line intact, {} line(s) out, 0 dropped. One policy \
             (`defer_policy`) on both arches; `stage()` is deleted, so drop-instantly cannot be \
             written -> PASS ::",
            filled,
            spins,
            BACKPRESSURE_SPINS,
            freed,
            freed + rest
        );
    } else {
        serial_println!(
            ":: SERWIT-1B: FAIL — filled={} t1_retry={} t2_retry={} t3_staged={} spins={} freed={} \
             rest={} dropped={} ::",
            filled,
            matches!(t1, Defer::Retry),
            matches!(t2, Defer::Retry),
            matches!(t3, Defer::Staged),
            spins,
            freed,
            rest,
            lost
        );
    }
}

// ── PWRDRAIN — the fixture: a full drain empties the ring, and the witness counts BYTES ──────────
//
// ### What it exercises
// The live ring and the live [`power_drain`], in the order a power verb runs them, minus the SMC —
// which is the one line of a shutdown a fixture may not execute, because the next instruction would
// take the machine and there would be no verdict to read. So the fixture proves everything up to it:
// fill the ring to [`SLOTS`], call `power_drain` exactly as `platform_shutdown` does, and assert that
// at least every staged line left, that at least every staged byte left, and — strictly — that the ring
// is EMPTY afterwards. The two `>=` are the direction the property points and not a hedge; the reason
// is at the predicate. The SMC's position relative to this call is the compiler's: there is one call
// and it is the statement before `psci_call` (`power.rs`).
//
//     ring filled to SLOTS x PWRDRAIN_LINE_LEN = 64 x 68 B = 4 352 B   (SO29's whole ring)
//     power_drain("pwrshutoff")  ->  lines = 64, bytes = 4 352
//     a following drain          ->  residue = 0
//
// 4 352 B is 22.6x [`DRAIN_BYTE_BUDGET`] (192 B) on purpose: the gap between "uncapped" and "capped"
// has to be wide enough that the fixture cannot pass by accident on a tree where the two spellings
// were swapped.
//
// ### The go-red
// Two, and the first is the regression this deliverable exists to prevent:
//   * RUNTIME, the realistic one — change `power_drain`'s `drain(...)` to `drain_capped(...)` (the
//     plausible "reuse the other spelling" edit). It compiles. The budget stops the drain after 3
//     lines of 68 B (68, 136, 204 — `drain_may_continue` is strictly `<`), so the fixture reads
//     `lines=3 residue=61` and prints `-> FAIL`, which `FAULT_PATTERNS` (`FAIL — `) turns into a
//     non-zero exit from `./arroyo test-arm`.
//   * RUNTIME, the blunt one — delete the `drain(...)` call from `power_drain` entirely: `lines=0
//     bytes=0 residue=64`, same `-> FAIL`.
// Both are runtime rather than compile-time by construction: `drain` and `drain_capped` have the same
// signature, which is exactly why a fixture and not a type is what holds this property.
//
// ### What it does NOT prove
// Stated rather than implied. It does not prove that the firmware call is reached, that `raw_write_str`
// outruns the SMC on real silicon, or that the Jetson's UART has flushed its own FIFO when power drops
// — none of those is observable from inside the machine. It proves the ring is empty and the bytes
// were handed to the port before the verb continues. The artifact half of the claim is
// `LC_ALL=C grep -a -o -F 'ring drained' target/aarch64_esp/kernel.elf`.

#[cfg(feature = "witness")]
static PWRDRAIN_DONE: AtomicBool = AtomicBool::new(false);

/// Width of one fixture fill line, `"[pwrdrain] fill NN " + DRAINCAP_PAD + "\n"`: 19 + 48 + 1. Named
/// so the byte assertion below is arithmetic the compiler can check rather than a magic number.
const PWRDRAIN_LINE_LEN: usize = 19 + 48 + 1;

const _: () = assert!(
    PWRDRAIN_LINE_LEN <= SLOT_LEN,
    "a fixture fill line must not truncate, or the byte count it asserts on is not the one staged"
);
const _: () = assert!(
    SLOTS * PWRDRAIN_LINE_LEN > DRAIN_BYTE_BUDGET * 8,
    "the fixture's ring must be many budgets wide, or capped and uncapped are indistinguishable"
);

/// PWRDRAIN, once per boot. Called from [`mirror_service`].
#[cfg(feature = "witness")]
fn pwrdrain_selftest() { if crate::tests::defer_polled("pwrdrain", pwrdrain_body, &PWRDRAIN_DONE) { return; } pwrdrain_body() } #[cfg(feature = "witness")] fn pwrdrain_body() { // BOOTVERDICTS2 (rmbp-ledger B616, R80): the poll registers `tests pwrdrain` and returns; the body runs when `tests` runs it (and from this poll, once, under `tests-at-boot`). LINE-NEUTRAL fold onto the signature line, before its first `//`: the body keeps its lines.
    if PWRDRAIN_DONE.swap(true, Ordering::Relaxed) && cfg!(feature = "tests-at-boot") {
        return;
    }
    if uart_absent() {
        // SERWIT-1D's machine stages nothing and drains nothing; `power_drain` there is a pair of
        // zeroes and a witness into a port that is not present. Nothing to exercise.
        serial_println!(
            ":: PWRDRAIN: SKIP — no 16550 on this machine, so there is no staged line for a power \
             verb to lose (SERWIT-1D); the budget arithmetic is asserted at compile time ::"
        );
        return;
    }

    let base_dropped = DROPPED.load(Ordering::Relaxed);
    // Start from an empty ring AND from a cleared loss-pending count: `drain` runs `report_losses`,
    // whose marker would otherwise ride the measured drain below and inflate its byte total.
    drain(draincap_wire);

    let mut filled = 0u64;
    for i in 0..SLOTS {
        if try_stage(format_args!("[pwrdrain] fill {:02} {}\n", i, DRAINCAP_PAD)) {
            note_submitted();
            filled += 1;
        } else {
            break;
        }
    }

    // The measured call — the same one `platform_shutdown` makes, with the SMC left off.
    let (lines, bytes) = power_drain("pwrshutoff");

    // "Empty" is a claim about the ring, so ask the ring, not the counter.
    // Another core may stage a line after the drain: a line this fixture staged and the drain left is the residue.
    let mut residue = 0u64;
    drain(|s| {
        residue += s.contains("[pwrdrain] fill") as u64;
        draincap_wire(s);
    });

    let lost = DROPPED.load(Ordering::Relaxed) - base_dropped;
    let want_bytes = filled as usize * PWRDRAIN_LINE_LEN;
    // The comparisons on `lines`/`bytes` are `>=`, and that is a statement about the machine, not a
    // hedge: this fixture runs on a live kernel with other cores printing, so a foreign line can be
    // staged between the fill loop and the drain. Foreign traffic can only ADD to what a full drain
    // emits — it can never subtract — so `>=` is exactly the direction the property points, while a
    // capped or absent drain lands FAR below `filled` and is caught. `residue == 0` is the strict
    // half and is the claim itself: the ring is empty when the verb continues.
    let pass = filled >= SLOTS as u64 / 2
        && lines >= filled
        && bytes >= want_bytes
        && residue == 0
        && lost == 0;

    if pass {
        serial_println!(
            ":: PWRDRAIN: a power verb drains the WHOLE ring before it calls the firmware — ring \
             filled to {} line(s) / {} B ({}x DRAIN_BYTE_BUDGET={}), one power_drain() put every \
             line on the wire (lines={} bytes={}) and left the ring EMPTY (residue={}), 0 dropped; \
             the witness `[pwrshutoff] ring drained lines={} bytes={}` is on the wire above this \
             verdict, and in `power.rs` the statement after it is the SMC -> PASS ::",
            filled,
            bytes,
            bytes / DRAIN_BYTE_BUDGET,
            DRAIN_BYTE_BUDGET,
            lines,
            bytes,
            residue,
            lines,
            bytes
        );
    } else {
        serial_println!(
            ":: PWRDRAIN: FAIL — filled={} lines={} bytes={} want_bytes={} residue={} dropped={} ::",
            filled,
            lines,
            bytes,
            want_bytes,
            residue,
            lost
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// S5DRAIN — the x86 S5 PORT drains, not just the `power.rs` route into it
// ═════════════════════════════════════════════════════════════════════════════════════════════════
//
// Trunk queue §5 (2026-09-12, SERDRAIN); `docs/dev/LEDGER.md` SO31; the ⚠ SCOPE box this closes stood
// in `power.rs:183-188` and in `serial_transport.md`'s "The power verbs drain first".
//
// ### What it exercises, and what makes it different from [`pwrdrain_selftest`]
// PWRDRAIN proves [`power_drain`] itself: a full drain empties the ring and counts the bytes. It says
// nothing about WHICH routes call it, and on x86 exactly one of the three did. This fixture proves the
// other end of that sentence: it calls `arch::acpi_power::s5_ring_flush` — **the symbol
// `acpi_power::poweroff`'s first statement calls**, `#[inline(never)]` so it is one call site and not
// two inlined copies — and asserts that a ring filled to [`SLOTS`] is EMPTY when it returns.
//
// So the pair reads: PWRDRAIN says the policy is right, S5DRAIN says the x86 firmware port runs that
// policy, and the one statement neither can execute is the PM1_CNT write itself — the same line
// PWRDRAIN leaves out for the SMC, and for the same reason. A fixture that powered the machine off
// would leave no verdict to read.
//
// x86-only, by the shape of the defect rather than by preference (ONE OS, `docs/dev/LAWS.md` §3): on
// aarch64 the desktop's Shut Down is `power::crystal_shutdown`, which has drained since SO31 part 3;
// there is no aarch64 caller that reaches a firmware power call without passing `power.rs`. The single
// `crate::arch::` reference here is at the PORT, which is where arch code is allowed to be.
//
// ### The go-red, both at runtime, because `drain` and `drain_capped` share a signature
//   * the realistic one — swap `s5_ring_flush`'s `power_drain(...)` for `drain_capped(draincap_wire)`:
//     the 192 B budget stops it after 3 lines of 67 B (67, 134, 201; `drain_may_continue` is strictly
//     `<`), the fixture reads `lines=3 residue=61` and prints `-> FAIL`, which `FAULT_PATTERNS` turns
//     into a non-zero exit from `UNAOS_WC=1 ./arroyo test 90`;
//   * the blunt one — delete the statement from `poweroff()`'s signature line and from
//     `s5_ring_flush`: `lines=0 bytes=0 residue=64`, same `-> FAIL`.
//
// Note what the second go-red does NOT catch on its own, said rather than implied: deleting only the
// fold on `poweroff()`'s signature line, and leaving `s5_ring_flush` intact, leaves this fixture green.
// That gap is one line of reading (`acpi_power.rs`, `pub fn poweroff() -> ! {`), it is the same gap
// PWRDRAIN names for the SMC, and it is the reason `s5_ring_flush` exists as a named symbol at all —
// the regression that is actually plausible is someone changing the DRAIN, not deleting the call.

/// Width of one S5DRAIN fill line, `"[s5drain] fill NN " + DRAINCAP_PAD + "\n"`: 18 + 48 + 1. One byte
/// narrower than [`PWRDRAIN_LINE_LEN`] because the tag is one character shorter; named so the byte
/// assertion is arithmetic the compiler checks rather than a magic number. UNGATED, like
/// [`PWRDRAIN_LINE_LEN`]'s rows below it: a `const` assertion emits no code, and a compile-time
/// go-red that only runs in the configuration nobody ships is the polarity trap LAWS §5 names.
const S5DRAIN_LINE_LEN: usize = 18 + 48 + 1;

const _: () = assert!(
    S5DRAIN_LINE_LEN <= SLOT_LEN,
    "a fixture fill line must not truncate, or the byte count it asserts on is not the one staged"
);
const _: () = assert!(
    SLOTS * S5DRAIN_LINE_LEN > DRAIN_BYTE_BUDGET * 8,
    "the fixture's ring must be many budgets wide, or capped and uncapped are indistinguishable"
);

#[cfg(all(target_arch = "x86_64", feature = "witness"))]
static S5DRAIN_DONE: AtomicBool = AtomicBool::new(false);

/// S5DRAIN, once per boot, x86 only. Called from [`mirror_service`].
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
fn s5drain_selftest() {
    if S5DRAIN_DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    if uart_absent() {
        // SERWIT-1D's machine (the rMBP: no 16550, the console is the FTDI cable) stages nothing and
        // drains nothing, so there is no staged line for an S5 to lose. The fold on `poweroff()`'s
        // signature is still compiled, and the arithmetic above still ran at `./arroyo check`.
        serial_println!(
            ":: S5DRAIN: SKIP — no 16550 on this machine, so there is no staged line for the direct \
             S5 route to lose (SERWIT-1D); the flush is compiled and its arithmetic asserted ::"
        );
        return;
    }

    // A round counts only when nobody else printed in it (SR11013): another task's print takes lines of the fill out of
    // the ring before the flush, so foreign traffic can make the flush's count smaller as well as larger.
    let (mut filled, mut lines, mut bytes, mut residue, mut lost) = (0u64, 0u64, 0usize, 0u64, 0u64);
    let mut rounds = 0u64;
    let quiet = alone(|| {
        rounds += 1;
        let base_dropped = DROPPED.load(Ordering::Relaxed);
        let said = SUBMITTED.load(Ordering::Acquire);
        filled = 0;
        for i in 0..SLOTS {
            if try_stage(format_args!("[s5drain] fill {:02} {}\n", i, DRAINCAP_PAD)) {
                note_submitted();
                filled += 1;
            } else {
                break;
            }
        }
        // The measured call: the exact symbol `acpi_power::poweroff` runs before it touches the chipset.
        (lines, bytes) = crate::arch::acpi_power::s5_ring_flush();
        let others = SUBMITTED.load(Ordering::Acquire) != said + filled;
        // "Empty" is a claim about the ring, so ask the ring, not the counter: a fill line the flush left is the residue.
        residue = 0;
        drain(|s| {
            residue += s.contains("[s5drain] fill") as u64;
            draincap_wire(s);
        });
        lost = DROPPED.load(Ordering::Relaxed) - base_dropped;
        if others { u64::MAX / 2 } else { filled } // no head moves that far: the round is not alone
    });
    if !quiet {
        serial_println!(":: S5DRAIN: rounds={} spoiled={} -> NOT RUN reason=others-printed ::", rounds, rounds);
        return;
    }
    let want_bytes = filled as usize * S5DRAIN_LINE_LEN;
    let pass = filled >= SLOTS as u64 / 2 && lines >= filled && bytes >= want_bytes && residue == 0 && lost == 0;

    if pass {
        serial_println!(
            ":: S5DRAIN: the x86 S5 PORT drains, so the DIRECT route drains too — ring filled to {} \
             line(s) / {} B ({}x DRAIN_BYTE_BUDGET={}), one `acpi_power::s5_ring_flush()` — the symbol \
             `poweroff()`'s first statement calls, which `video/crystal.rs` Shut Down and \
             `video/instgui.rs` reach WITHOUT `power.rs` — put every line on the wire (lines={} \
             bytes={}) and left the ring EMPTY (residue={}), 0 dropped; same `power_drain` entry point \
             and same `[pwrshutoff]` family as `power.rs`, so there is ONE drain policy rounds={} spoiled={} -> PASS ::",
            filled,
            bytes,
            bytes / DRAIN_BYTE_BUDGET,
            DRAIN_BYTE_BUDGET,
            lines,
            bytes,
            residue,
            rounds,
            rounds - 1
        );
    } else {
        serial_println!(
            ":: S5DRAIN: FAIL — filled={} lines={} bytes={} want_bytes={} residue={} dropped={} rounds={} spoiled={} ::",
            filled,
            lines,
            bytes,
            want_bytes,
            residue,
            lost,
            rounds,
            rounds - 1
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// SINKDRAIN — a power verb's drain goes to `_print`'s SINK SET, not to one arch port
// ═════════════════════════════════════════════════════════════════════════════════════════════════
//
// Trunk queue §5 (2026-09-15, RBTDRAIN's finding, MEASURED on the cable); `rmbp-ledger` A3; doc
// `docs/dev/OS/02_KERNEL_CORE/serial_transport.md` §"The power verbs drain first".
//
// ### The defect
// [`power_drain`] emptied the staging ring into `crate::arch::serial::raw_write_str` — on x86 the
// 16550 at 0x3F8 and NOTHING ELSE — and wrote its own `[<tag>] ring drained lines=N bytes=M` tally
// through the same single port. `_print` does not write to one sink; on x86 it writes to the UART
// **and** the FTDI mirror ring (`arch/x86_64/serial.rs`, the `ftdi::mirror` tap), which on the 2012
// rMBP is the machine's ONLY console. So on that board every line a contended `_print` had DEFERRED
// into the ring was CONSUMED by the power verb into a port that does not exist, and the witness that
// was supposed to report the flush went with it. PWRDRAIN (SO31) and S5DRAIN (SO39) are both correct
// and both a no-op for the reader there: they proved the ring was emptied and said nothing about
// WHICH SINKS received it — which is the half that had never been asserted anywhere.
//
// RBTDRAIN measured the two facts one line apart in one run: the cable's tail carried
// `[pwrreboot] reboot verb invoked …` and `[pwrreboot] ftdi flushed bytes=210 …` (those go through
// `_print`), while `[pwrreboot] ring drained lines=0 bytes=0` appeared ONLY in `target/serial.log`.
//
// ⚠ NOT rMBP-only in principle: any board whose console is not the arch's raw port has it.
//
// ### The fix, and why it is UNGATED
// [`sink_write`] — one already-formatted line to every sink `_print` reaches on this arch, taking
// none of `_print`'s locks. This is TRANSPORT CORRECTNESS, not an instrument, so it ships in every
// build of both arches; the LOCKFIX / S5DRAIN / RBTDRAIN precedent is the same one. Only the witness
// below is behind `witness`.
//
// ### Why `ftdi::mirror` and not a private copy of its body
// Because that function already carries, audited, every discipline this call site needs, and a second
// spelling of a contended-sink policy is exactly how two divergent policies happen (SERWIT-1B PARITY
// is this module's own scar from that). `mirror` is `try_lock`-ONLY, so a power path can never block
// on it and the mirror can never invert against the primary wire; it drains its own staging ring into
// the capture ring under that lock; its fallback is bounded (stage into the tap's `LineRing`, then one
// free retry at the ring) and its failures are COUNTED in [`TAP_FTDI`] rather than lost in silence —
// which is what lets the tally below say `mirror=SKIPPED` as a measurement instead of an assumption.
//
// And it does NOT loop. `mirror` never calls `_print` and never touches THIS module's staging ring;
// a drained line re-submitted to `_print` would be re-staged into the very ring it was just drained
// out of, which is the one shape this function may not have.
//
// ### aarch64 is untouched, and that is a statement about the sink set
// `arch/aarch64/serial.rs`'s `_print` mirrors to fbcon and the selftest ring and NEVER to this cable,
// so on that arch the sink set is the UART alone and parity with `_print` means changing nothing.
// The mirror leg and the tally's ` mirror=` suffix are both `#[cfg(target_arch = "x86_64")]`, the
// aarch64 tally is the pre-SINKDRAIN literal with the pre-SINKDRAIN argument count, every mechanism
// edit in this file was made LINE-NEUTRAL and this whole block is a FILE-TAIL append — so no
// `panic::Location` on that arch moves. Structural, not measured: no aarch64 image was built here.

/// SINKDRAIN — deliver ONE already-formatted line to the same set of sinks `_print` reaches on this
/// arch, taking none of `_print`'s locks and never re-entering the staging ring.
///
/// The caller is [`power_drain`], i.e. a verb whose next statement is the SMC or the PM1_CNT write.
/// Everything here is therefore `try_lock`-only or lock-free and bounded; see the block above.
fn sink_write(s: &str) {
    // The arch's raw, lock-free, bounded UART primitive — unchanged, and still FIRST. Where a 16550
    // exists this is the shortest path to a human and the one the panic and WEDGE-2 paths share;
    // where it does not, it is a bounded TX-ready poll that times out into the void, exactly as it
    // did before this function existed. Nothing that used to reach the wire stops reaching it.
    crate::arch::serial::raw_write_str(s);
    // The FTDI mirror ring — the bench rMBP's ONLY console, and x86-only because it is in `_print`'s
    // sink set on x86 only. `format_args!("{}", s)` re-presents the already-formatted line as
    // `Arguments` without a copy and without an allocation; `mirror` pushes it into the capture ring
    // (or, contended, into its own `LineRing`, which the next acquisition of that ring folds in — and
    // on a power path that acquisition is RBTDRAIN's `ftdi_flush_sync`).
    #[cfg(target_arch = "x86_64")]
    crate::drivers::xhci::ftdi::mirror(format_args!("{}", s));
}

/// SINKDRAIN — the FTDI mirror's cumulative loss count, so [`power_drain`] can report whether the
/// sink it gained actually took the lines instead of asserting that it did.
///
/// A literal 0 on any arch where that mirror is not in `_print`'s sink set, which is what keeps
/// [`mirror_note`]'s x86-only spelling honest rather than merely absent.
#[inline]
fn mirror_dropped() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        TAP_FTDI.dropped.load(Ordering::Relaxed)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        0
    }
}

/// SINKDRAIN — `ok` when the mirror took every line this drain handed it, `SKIPPED` when at least one
/// line could not be placed (the capture ring contended AND its staging ring full).
///
/// `base` is [`mirror_dropped`] read before the drain, so this is the WINDOW's delta and not a boot
/// total — a tally that read `SKIPPED` because something lost a line an hour earlier would be an
/// instrument nobody could act on. The raw UART leg has already run for those lines either way; this
/// word says which half of the sink set the reader is holding.
#[cfg(target_arch = "x86_64")]
fn mirror_note(base: u64) -> &'static str {
    if TAP_FTDI.dropped.load(Ordering::Relaxed) == base {
        "ok"
    } else {
        "SKIPPED"
    }
}

// ── SINKDRAIN, the witness ───────────────────────────────────────────────────────────────────────
//
// ### What it exercises, and what makes it different from PWRDRAIN
// PWRDRAIN fills the ring, calls [`power_drain`] and asserts the ring is EMPTY afterwards. Every one
// of those clauses is still true on a tree with this defect, because "empty" is a claim about the
// RING and the defect is about the SINKS. This fixture asserts the other half: it stages lines, calls
// `power_drain` exactly as a verb does (minus the firmware call — the one statement a fixture may not
// execute, for PWRDRAIN's stated reason), and then ASKS THE CABLE'S RING what it received.
//
// The measurement is `ftdi::peek_recent`, the capture ring's existing read path: `try_lock` only, no
// mutation, no consumption, so looking does not change what the cable later replays. It returns the
// NEWEST bytes, and this fixture runs from `mirror_service` — the x86 BSP main loop, IF=1, no locks —
// so between `power_drain` returning and the peek there is no `drain_ftdi` pass on this core and the
// newest bytes in that ring are this fixture's own.
//
// ### Why there is NO `uart_absent()` SKIP, unlike the three fixtures above it
// Those three skip on a machine with no 16550 because nothing is ever staged there (SERWIT-1D) and
// they have nothing to exercise. This one is the opposite case by construction: the board with no
// 16550 is the board the defect is ABOUT. It stages directly rather than through `_print`, so it runs
// identically in both configurations, and on the rMBP it is the only fixture in this file that can go
// red for the right reason. The cost is that a staged-and-drained line charges `EMITTED`, which
// SERWIT-1D's `emitted == 0` clause forbids on that board — harmless here and stated rather than
// discovered: `serwit_verdict` is printed during the boot fixtures and this runs on entry to the main
// loop, so its window has closed. PWRDRAIN and S5DRAIN charge `EMITTED` the same way for the same
// reason and have since SO31.
//
// ### The go-red
// Delete the `ftdi::mirror` leg from [`sink_write`] — i.e. route the drain back to the raw port only,
// which is the tree exactly as it stood before this commit. It compiles. The staged lines and the
// tally still leave through the 16550 and still empty the ring, so PWRDRAIN and S5DRAIN stay green;
// this fixture reads `on_cable=0 tally_on_cable=false` and prints `-> FAIL`, which mbench's
// `DEFAULT_FORBIDS` turns into a non-zero exit from `UNAOS_USBSERIAL=1 UNAOS_WC=1 ./arroyo test`.
// That the other two fixtures cannot see the mutation is the point of this one existing.

#[cfg(all(target_arch = "x86_64", feature = "witness"))]
static SINKDRAIN_DONE: AtomicBool = AtomicBool::new(false);

/// The token every SINKDRAIN fill line carries. 15 bytes, far past LLVM's <=8-byte immediate
/// encoding, so `LC_ALL=C grep -a -o -F` finds it in the artifact and `awk 'index($0,…)'` finds it in
/// a capture; it appears in no other line in the tree, which is what makes counting it in the capture
/// ring a measurement rather than an estimate.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
const SINKDRAIN_TOKEN: &str = "SINKDRAIN-CABLE";

/// 32 bytes of ballast, so a fill line is wide enough to be a real line and narrow enough that the
/// whole fill fits the peek window below with room to spare for foreign traffic.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
const SINKDRAIN_PAD: &str = "0123456789ABCDEF0123456789ABCDEF";

/// Lines the fixture stages. Deliberately NOT [`SLOTS`]: this fixture's claim is about SINKS, not
/// about depth or budget, and a fill that filled the ring would put 4 KiB through the cable's 256 KiB
/// capture ring on every witness boot for no added evidence.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
const SINKDRAIN_FILL: u64 = 8;

/// Width of one fill line, `"[sinkdrain] fill NN " + TOKEN + " " + PAD + "\n"`: 17 + 2 + 15 + 1 + 32
/// + 1. Named so the window arithmetic below is checked by the compiler rather than trusted.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
const SINKDRAIN_LINE_LEN: usize = 17 + 2 + 15 + 1 + 32 + 1;

/// How much of the capture ring's tail the fixture reads back. A stack frame on the main loop, so it
/// is sized to the claim and not padded: the fill plus its tally plus 300 B of slack for whatever
/// another core printed into the mirror during the drain.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
const SINKDRAIN_PEEK_B: usize = 1024;

#[cfg(all(target_arch = "x86_64", feature = "witness"))]
const _: () = assert!(
    SINKDRAIN_LINE_LEN <= SLOT_LEN,
    "a fixture fill line must not truncate, or the line the cable is checked for is not the one staged"
);
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
const _: () = assert!(
    SINKDRAIN_FILL as usize * SINKDRAIN_LINE_LEN + 128 <= SINKDRAIN_PEEK_B,
    "the peek window must hold the whole fill AND its tally, or `on_cable` measures the window"
);

/// Non-overlapping occurrences of `needle` in `hay`. Alloc-free and bounded by `hay.len()`; the
/// fixture's only reader of the capture ring's bytes.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
fn count_occurrences(hay: &[u8], needle: &[u8]) -> u64 {
    if needle.is_empty() || hay.len() < needle.len() {
        return 0;
    }
    let mut n = 0u64;
    let mut i = 0usize;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            n += 1;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    n
}

/// SINKDRAIN, once per boot, x86 only. Called from [`mirror_service`], last of the four.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
fn sinkdrain_selftest() { if crate::tests::defer("sinkdrain", sinkdrain_selftest) { return; } // QUIETBOOT2 (B325, R80): a boot fixture — `tests sinkdrain` fires it.
    if SINKDRAIN_DONE.swap(true, Ordering::Relaxed) {
        return;
    }

    let base_dropped = DROPPED.load(Ordering::Relaxed);
    let base_mirror_dropped = TAP_FTDI.dropped.load(Ordering::Relaxed);
    // Start from an empty ring AND a cleared loss-pending count, for PWRDRAIN's reason: `drain` runs
    // `report_losses`, whose marker would otherwise ride the measured drain. Through `sink_write`, so
    // the pre-clear does not itself lose a line on a board with no 16550 — which would be this
    // fixture committing the defect it exists to catch.
    drain(sink_write);

    let mut staged = 0u64;
    for i in 0..SINKDRAIN_FILL {
        // `try_stage` is the exact call `defer_contended` makes when a contended producer defers, so
        // the ring state this measures IS the contended state and not a model of it. Going through
        // `defer_contended` itself would need the ring FULL to reach its retry arm, which is
        // SERWIT-1B's claim, not this one. `note_submitted` for each line that landed, so the
        // conservation law covers them (a line charged to `EMITTED` with no matching `SUBMITTED` is
        // the accounting lie SERWIT-1D closed).
        if try_stage(format_args!(
            "[sinkdrain] fill {:02} {} {}\n",
            i, SINKDRAIN_TOKEN, SINKDRAIN_PAD
        )) {
            note_submitted();
            staged += 1;
        } else {
            break;
        }
    }

    // The measured call — the same one `platform_shutdown` and `acpi_power::s5_ring_flush` make, with
    // the firmware call left off. The tag is a fixture tag on purpose: `[pwrshutoff]`/`[pwrreboot]`
    // are `power.rs`'s families and a fixture must not put a verb's witness on the wire.
    let (drained, bytes) = power_drain("sinkdrain-test");

    // Ask the CABLE'S ring what it received. Bounded retry rather than one shot: `peek_recent`
    // answers `None` when the capture ring is momentarily held by another core's `mirror`, and `None`
    // is "busy", never "empty" — reading it as empty would false-fail this gate on ordinary overlap.
    let mut peek = [0u8; SINKDRAIN_PEEK_B];
    let mut seen = 0usize;
    let mut tries = 0u32;
    loop {
        if let Some(n) = crate::drivers::xhci::ftdi::peek_recent(&mut peek) {
            seen = n;
            break;
        }
        tries += 1;
        if tries >= 1024 {
            break;
        }
        core::hint::spin_loop();
    }
    let on_cable = count_occurrences(&peek[..seen], SINKDRAIN_TOKEN.as_bytes());
    // The needle carries THIS fixture's tag, and that is a measured requirement rather than a
    // stylistic one: the first cut of this clause looked for `] ring drained lines=` and the go-red
    // run scored it TRUE on a tree with the mirror leg deleted — `PWRDRAIN`'s own verdict QUOTES its
    // witness (`the witness \`[pwrshutoff] ring drained lines=64 …\` is on the wire above this
    // verdict`) and that verdict reaches the cable through `_print`, not through `power_drain`. A
    // conjunct satisfied by another line's prose is a constant, and a constant in a PASS predicate is
    // what `docs/dev/LAWS.md` §5 calls a check that cannot fire. `[sinkdrain-test]` appears in no
    // other line in the tree, so this one is two-valued: 1 on the green cable, 0 on the go-red's.
    let tally_on_cable = count_occurrences(&peek[..seen], b"[sinkdrain-test] ring drained lines=") > 0;

    // "Empty" is a claim about the ring, so ask the ring, not the counter — PWRDRAIN's clause, kept
    // so a regression that broke the drain itself cannot hide behind a green sink clause.
    let mut residue = 0u64;
    drain(|s| {
        residue += 1;
        sink_write(s);
    });

    let lost = DROPPED.load(Ordering::Relaxed) - base_dropped;
    let mirror_lost = TAP_FTDI.dropped.load(Ordering::Relaxed) - base_mirror_dropped;
    // `drained >= staged` for PWRDRAIN's stated reason (a foreign line can be staged between the fill
    // loop and the drain, and foreign traffic can only ADD). `on_cable == staged` is strict and is the
    // claim itself; interference can only make it SMALLER, so this clause can false-fail on an
    // unlucky run and can never false-pass — the direction LAWS §5 asks for.
    let pass = staged == SINKDRAIN_FILL
        && drained >= staged
        && on_cable == staged
        && tally_on_cable
        && residue == 0
        && lost == 0
        && mirror_lost == 0;

    if pass {
        serial_println!(
            ":: SINKDRAIN: staged={} drained={} on_cable={} — a power verb's drain reaches `_print`'s \
             SINK SET, not one arch port: {} line(s) staged into the ring went out the raw 16550 AND \
             landed in the FTDI capture ring ({} B of its tail read back), the tally \
             `[sinkdrain-test] ring drained lines={} bytes={}` is on the cable too (tally_on_cable={}), \
             ring EMPTY after (residue={}), 0 dropped on either transport (mirror_lost={}). Before \
             this, all {} lines and the tally went to 0x3F8 alone — which the bench rMBP does not have \
             -> PASS ::",
            staged,
            drained,
            on_cable,
            staged,
            seen,
            drained,
            bytes,
            tally_on_cable,
            residue,
            mirror_lost,
            staged
        );
    } else {
        serial_println!(
            ":: SINKDRAIN: FAIL — staged={} drained={} on_cable={} tally_on_cable={} peeked={}B \
             peek_tries={} residue={} dropped={} mirror_dropped={} -> FAIL ::",
            staged,
            drained,
            on_cable,
            tally_on_cable,
            seen,
            tries,
            residue,
            lost,
            mirror_lost
        );
    }
}
// ── SERWIRE (SO45) — WHAT A CAPPED DRAIN ACTUALLY COSTS, MEASURED WHERE THE BOARD RUNS ──────────
//
// ### Why this exists: the cap is on the metal path, and the stall did not move
//
// SO29 concluded that `[comp2] max_us` is the serial staging-ring drain, and SO31/SERDRAIN capped
// one drain's BYTES at [`DRAIN_BYTE_BUDGET`] = 192 to bound it. The cap IS on the path the aarch64
// metal boot takes, with no `cfg` anywhere on it:
//
//     video/wm.rs:14451          comp2_emit(span)                      (`witness`)
//     video/wm.rs:13462          crate::census_println!("[comp2] rollup …")
//     arch/aarch64/serial.rs:284 serial_println! -> aarch64::serial::_print
//     arch/aarch64/serial.rs:177 _print
//     arch/aarch64/serial.rs:203   arch::without_interrupts(|| {
//     arch/aarch64/serial.rs:224     SERIAL_PORT.try_lock()
//     arch/aarch64/serial.rs:238     serial_ring::drain_capped(&mut sink)   <-- THE CAP, NO cfg
//     serial_ring.rs:710             drain_into(.., DRAIN_BYTE_BUDGET)
//     serial_ring.rs:842             drain_may_continue(paid, 192)
//     arch/aarch64/serial.rs:141   SerialPort::write_str -> write_byte -> tegra::write_byte (:64)
//
// [`DRAINCAP_PAD`] is a different object and is NOT on that path: it is `witness`-gated fixture
// padding (this file, above), read only by `draincap_selftest`, `backpressure_selftest`,
// `pwrdrain_selftest` and `s5drain_selftest`, all of which are called only from [`mirror_service`] —
// which LEDGER SO41 proved is unreachable on the Jetson flight image. The CAP CONSTANT
// [`DRAIN_BYTE_BUDGET`] is ungated and is compiled into every image on both arches.
//
// ### The arithmetic, and why it refutes the mechanism rather than the fix
//
// 115200 8N1 = 10 bits/byte = 11 520 B/s = 86.805 us/byte. `drain_into` tests the budget BEFORE it
// takes a line and the test is strictly `<`, so one capped drain pays at most
// `DRAIN_BYTE_BUDGET - 1 + <widest line it took>`:
//
//     render14 boot 1 mean line 143.1 B  ->  191 + 143 =   334 B =  29.0 ms
//     render14 boot 1 max  line 1135 B   ->  191 + 1135 = 1326 B = 115.1 ms
//     SO31's stated 68 B shape            ->  191 +  68 =   259 B =  22.5 ms
//
// against a measured `[comp2] max_us` of 361 130 / 359 500 / 348 593 us (boots 1/2/5) and 367 166 us
// on boot 3. 361 130 us / 86.805 us/B = **4 161 bytes** — 21.7 budgets, and 1.05 whole staging rings
// of the 68 B shape (64 x 68 = 4 352 B). The capped drain cannot produce that number in ONE drain,
// so either SO29's mechanism is wrong or a single composite pass contains many prints. Two readings
// off the flight capture say the first:
//
//   * render14 boot 1 has ZERO `[serial] dropped` lines (`awk 'index($0,"[serial] dropped")'` = 0)
//     where the pre-SERDRAIN render13 boot 1 had `dropped 5331 lines in 192 events`. The ring never
//     reached SLOTS on the flight at all, and a ring that never fills has no 64 lines to drain.
//   * render14 boot 3's power verb reports `[pwrshutoff] ring drained lines=1 bytes=163` — the WHOLE
//     staging ring held ONE line at shutdown — on the same boot that read `max_us=367166`.
//
// Neither is conclusive on its own: both are snapshots, and a span-total of drain time is what the
// question needs. That is what this instrument is.
//
// ### What it measures, and why a SPAN TOTAL settles it without per-pass brackets
//
// [`drain_capped`] is the one spelling both arches' `_print` uses, and it is exactly the object
// SERDRAIN capped. Every call is charged here in CYCLES and in BYTES. [`wire_take`] hands the
// accumulated span to `video/wm.rs`'s `comp2_emit`, which drains it on the SAME rollup cadence and
// against the SAME span as `max_us` — so the two numbers are comparable without any new bracket in
// the compositor. **A span total is an upper bound on any single pass inside that span**, so
// `drain_us < max_us` is arithmetic proof that the pass that produced `max_us` did not spend it in
// the ring drain. That is the whole adjudication, and it needs no per-pass attribution, which is
// what makes it fit the one site in `wm.rs` this arc is allowed to touch.
//
// The uncapped spellings ([`drain`], [`power_drain`], [`discard_staged`]) are deliberately NOT
// charged: they run in panic and power contexts, never inside a composite pass, and counting them
// would put a shutdown flush into a drag-stall number. [`serwire_selftest`] asserts both directions.
//
// ### Cost
// `witness`-gated, so it does not exist in the default image. In a witness build the hot path adds
// two `now_cycles()` reads (one `rdtsc` / one `mrs cntvct_el0`) and five relaxed atomics per print,
// and ZERO bytes of UART — the wire cost is the single latched `[serwire]` line `wm.rs` prints, at
// most once per boot. See `docs/dev/OS/02_KERNEL_CORE/serial_transport.md` §SERWIRE.

/// SERWIRE — cycles spent inside [`drain_capped`] since the last [`wire_take`]. Cycles, not
/// microseconds: the conversion needs the arch's timer rate and that reader lives in `video::wcg`,
/// so the transport stores the raw clock and the consumer converts it.
#[cfg(feature = "witness")]
static WIRE_CYC: AtomicU64 = AtomicU64::new(0);
/// SERWIRE — bytes emitted by those drains. The currency the UART charges (86.805 us each).
#[cfg(feature = "witness")]
static WIRE_B: AtomicU64 = AtomicU64::new(0);
/// SERWIRE — how many capped drains the span took. `WIRE_B / WIRE_N` is the mean drain, which the
/// cap says must sit under `DRAIN_BYTE_BUDGET + <line>`.
#[cfg(feature = "witness")]
static WIRE_N: AtomicU64 = AtomicU64::new(0);
/// SERWIRE — the single most expensive drain of the span, in cycles. This is the number SO31's
/// 22.6 ms bound is a claim about, so it is reported rather than inferred from the mean.
#[cfg(feature = "witness")]
static WIRE_MAX_CYC: AtomicU64 = AtomicU64::new(0);
/// SERWIRE — the widest single drain of the span, in bytes. Bounded by the cap at
/// `DRAIN_BYTE_BUDGET - 1 + SLOT_LEN`; a reading above that convicts the cap itself.
#[cfg(feature = "witness")]
static WIRE_MAX_B: AtomicU64 = AtomicU64::new(0);

/// SERWIRE — charge ONE capped drain. Relaxed throughout: this runs IRQ-masked with the UART Mutex
/// held, so it may not block, allocate, print or take a second lock, and the numbers are a span
/// total read by one consumer long afterwards — no ordering between them is load-bearing.
#[cfg(feature = "witness")]
#[inline]
fn wire_charge(cyc: u64, bytes: u64) {
    WIRE_CYC.fetch_add(cyc, Ordering::Relaxed);
    WIRE_B.fetch_add(bytes, Ordering::Relaxed);
    WIRE_N.fetch_add(1, Ordering::Relaxed);
    WIRE_MAX_CYC.fetch_max(cyc, Ordering::Relaxed);
    WIRE_MAX_B.fetch_max(bytes, Ordering::Relaxed);
}

/// SERWIRE — [`drain_capped`] with the odometer around it. Split out of `drain_capped` rather than
/// written inline there because the knob-off build must keep `drain_capped`'s body on ITS OWN LINE,
/// unchanged, or every `panic::Location` below it in this file moves (LEDGER P7).
#[cfg(feature = "witness")]
fn wire_measured<F: FnMut(&str)>(mut emit: F) {
    let t0 = crate::arch::now_cycles();
    let mut n = 0u64;
    drain_into(
        |s| {
            n += s.len() as u64;
            emit(s);
        },
        &EMITTED,
        true,
        DRAIN_BYTE_BUDGET,
    );
    wire_charge(crate::arch::now_cycles().saturating_sub(t0), n);
}

/// SERWIRE — drain the odometer: `(drains, bytes, cycles, max_cycles, max_bytes)`, every cell reset
/// to zero so the next reading is a SPAN and not a running total.
///
/// Called once per `[comp2]` rollup by `video/wm.rs`, unconditionally — the swap happens on every
/// rollup even after the latched line has been said, so the odometer never becomes a boot total that
/// a later reader would mistake for a span.
#[cfg(feature = "witness")]
pub fn wire_take() -> (u64, u64, u64, u64, u64) {
    (
        WIRE_N.swap(0, Ordering::Relaxed),
        WIRE_B.swap(0, Ordering::Relaxed),
        WIRE_CYC.swap(0, Ordering::Relaxed),
        WIRE_MAX_CYC.swap(0, Ordering::Relaxed),
        WIRE_MAX_B.swap(0, Ordering::Relaxed),
    )
}

// ── SERWIRE's fixture — the odometer is wired to the CAPPED drain and to nothing else ────────────
//
// The instrument's realistic failure is that it reads ZERO for the wrong reason: unwired, gated out,
// or charged on a spelling `_print` does not use. A zero then prints `-> NOT-DRAIN` and acquits the
// drain on no evidence, which is the exact shape of the acquittal SO29 had to undo (SO30's `wcd_us`
// read 0 through the whole flood). So the fixture asserts the charge in BOTH directions on the live
// ring and the live policy, in the order `_print` runs them.
//
//     stage SERWIRE_FILL lines of SERWIRE_LINE_B      ->  8 x 67 B staged
//     drain_capped(...)                               ->  drains=1 bytes=201  (3 lines: 0,67,134 < 192)
//     drain(...)            [the UNCAPPED spelling]   ->  drains=0 bytes=0, residue 5 lines
//
// 201 B is `DRAIN_BYTE_BUDGET - 1 + SERWIRE_LINE_B` rounded to whole lines, and it is the SAME
// arithmetic DRAINCAP asserts, read through the new counters instead of through the fixture's own
// tally — so the two fixtures convict each other if either drifts.
//
// ### The go-red, both at runtime (a compile-time form is not available: `wire_charge` has no type
// ### that distinguishes it from not being called at all)
//   * THE REALISTIC ONE — delete the `wire_charge(...)` call from [`wire_measured`]. The odometer
//     reads `drains=0 bytes=0` where the fill provably went out, and the verdict is
//     `:: SERWIRE: FAIL — capped_drains=0 capped_b=0 want_b=201 … ::`. This is the mutation that
//     matters: it is the failure in which the metal line would print a confident, wrong acquittal.
//   * THE CAP ONE — change [`drain_capped`] to `drain_into(.., usize::MAX)`. The single drain then
//     takes all 8 lines, `capped_b=536` exceeds `SERWIRE_BOUND_B=259`, residue is 0, and the verdict
//     is FAIL. That mutation also reds DRAINCAP, which is the point: one cap, two witnesses.
//
// ### What it costs
// On the x86 witness ladder, 8 x 67 = 536 B of fill plus one verdict line. On the Jetson flight image
// it costs NOTHING AT ALL, and that is not a claim about this fixture: [`mirror_service`] is
// unreachable on that board (LEDGER SO41), so no fixture in this file has ever executed there. The
// flight-boot wire cost of SERWIRE is the latched `[serwire]` line in `video/wm.rs` and nothing else.

/// Width of one SERWIRE fill line, `"[serwire] fill NN " + DRAINCAP_PAD + "\n"`: 18 + 48 + 1. Named
/// so the byte assertions are arithmetic the compiler checks rather than magic numbers.
const SERWIRE_LINE_B: usize = 18 + 48 + 1;
/// One capped drain's ceiling for THIS line width — [`DRAIN_BYTE_BUDGET`]'s "the bound this actually
/// gives", instantiated: the budget plus the one line that may straddle it.
const SERWIRE_BOUND_B: usize = DRAIN_BYTE_BUDGET + SERWIRE_LINE_B;
/// How many lines the fixture stages. Chosen so the fill is MORE than one budget and LESS than the
/// ring, which is what lets one capped drain and one uncapped drain each have work to do.
const SERWIRE_FILL: usize = 8;
/// What one capped drain must emit from that fill: whole lines while `paid < DRAIN_BYTE_BUDGET`.
/// 0, 67 and 134 are all under 192; 201 is not. Three lines.
const SERWIRE_WANT_B: usize = 3 * SERWIRE_LINE_B;

const _: () = assert!(
    SERWIRE_LINE_B <= SLOT_LEN,
    "a fixture fill line must not truncate, or the byte count it asserts on is not the one staged"
);
const _: () = assert!(
    SERWIRE_WANT_B <= SERWIRE_BOUND_B,
    "the drain the fixture expects must sit inside the cap's own stated bound"
);
const _: () = assert!(
    SERWIRE_FILL * SERWIRE_LINE_B > SERWIRE_BOUND_B,
    "the fill must outlast one capped drain, or capped and uncapped are indistinguishable"
);
const _: () = assert!(
    SERWIRE_FILL < SLOTS,
    "the fill must fit the ring without back-pressure, or `filled` is not SERWIRE_FILL"
);

#[cfg(feature = "witness")]
static SERWIRE_DONE: AtomicBool = AtomicBool::new(false);

/// SERWIRE, once per boot. Called from [`mirror_service`], LAST — it fills the ring and empties it
/// again, for the same reason PWRDRAIN states, and it must not run before a fixture that reads it.
#[cfg(feature = "witness")]
fn serwire_selftest() { if crate::tests::defer_polled("serwire", serwire_body, &SERWIRE_DONE) { return; } serwire_body() } #[cfg(feature = "witness")] fn serwire_body() { // BOOTVERDICTS2 (rmbp-ledger B616, R80): the poll registers `tests serwire` and returns; the body runs when `tests` runs it (and from this poll, once, under `tests-at-boot`). LINE-NEUTRAL fold onto the signature line, before its first `//`: the body keeps its lines.
    if SERWIRE_DONE.swap(true, Ordering::Relaxed) && cfg!(feature = "tests-at-boot") {
        return;
    }
    if uart_absent() {
        serial_println!(
            ":: SERWIRE: SKIP — no 16550 on this machine, so no drain reaches a wire to be charged \
             for (SERWIT-1D); the cap arithmetic is asserted at compile time ::"
        );
        return;
    }
    let mut got = [0u64; 8];
    let want = [SERWIRE_FILL as u64, 1, SERWIRE_WANT_B as u64, SERWIRE_WANT_B as u64, 0, 0, (SERWIRE_FILL - 3) as u64, 0];
    let quiet = alone(|| {
        let lost = DROPPED.load(Ordering::Relaxed);
        // Zero the odometer so the span this fixture measures is its own and not the boot so far.
        let _ = wire_take();
        let filled = (0..SERWIRE_FILL).filter(|i| try_stage(format_args!("[serwire] fill {:02} {}\n", i, DRAINCAP_PAD))).count() as u64;
        // The CAPPED spelling — the one both arches' `_print` calls.
        drain_capped(draincap_wire);
        let (cap_n, cap_b, _, _, cap_max_b) = wire_take();
        // The UNCAPPED spelling — the panic and power path. It must charge NOTHING, or a shutdown flush
        // would land in a drag-stall number.
        let mut residue = 0;
        drain(|s| {
            residue += 1;
            draincap_wire(s);
        });
        let (unc_n, unc_b, ..) = wire_take();
        got = [filled, cap_n, cap_b, cap_max_b, unc_n, unc_b, residue, DROPPED.load(Ordering::Relaxed) - lost];
        filled
    });
    // The odometer is charged by `drain_capped` and by nothing else.
    alone_verdict("SERWIRE: filled,capped_drains,capped_b,capped_max_b,uncapped_drains,uncapped_b,residue,dropped", quiet, &got, &want);
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// SERIALTX (rmbp-ledger B154; off EHCIDARK B146 and LEDGER SO29/SO45) — WHAT ONE `_print` COSTS,
// AND WHERE IT SPENDS IT
// ═════════════════════════════════════════════════════════════════════════════════════════════════
//
// ### The question SO29, SO45 and B146 each answered half of
//
// SO29 measured the RING DRAIN and capped it ([`DRAIN_BYTE_BUDGET`]). SO45 built the odometer that
// proves the cap is where the drain cost goes (`[serwire]`, the `WIRE_*` counters above). B146
// measured, on flight 11, that `service_ehci_hid`'s pass period collapses 1.08 ms -> 6.46 ms in the
// capture's burst seconds and named the serial console as the owner. **Nobody had yet measured the
// cost of a print's OWN emission**, and the drain is only one of the four terms a `_print` pays:
//
//   1. the RING DRAIN            — SO45 measures this one, and only this one
//   2. the OWN-LINE EMISSION     — this print's line, byte by byte at the UART
//   3. the CONTENDED-LOCK SPIN   — SERWIT-1B's bounded backpressure turns
//   4. the four POST-MASK TAPS   — fbcon, the FTDI mirror, `tste`, the flight recorder
//
// Terms 1-3 ran INSIDE `interrupts::without_interrupts` and term 4 outside it. The census below
// splits all four and reports them on one line, `[sertx]`, so a flight capture says which term owns
// the tail instead of leaving it to be inferred from a correlation.
//
// ### The census is UNCONDITIONAL, and that is a deliberate cost
//
// Every other instrument in this file is `witness`-gated, which is right for a fixture: it runs once
// and its wire cost is a verdict line. This one is not, because the thing it measures only exists on
// the images that are NOT witness builds — `esp-x86` media, the card a flight boots (LAWS §5, the
// default-quiet-knob polarity rule: coverage of the ON state is coverage of a build nobody boots).
// A `witness`-gated `[sertx]` would be absent from every image that has ever produced a dark window.
// The price is two `now_cycles()` reads and a handful of relaxed atomics per print, against a print
// that already costs microseconds, plus one rollup line per [`SERTX_PERIOD_MS`].
//
// ⚠ **It therefore MOVES the default image, and `./arroyo knoboff` will say so.** That is the honest
// outcome for a change to unconditional console code and not a defect to be gated away; what knoboff
// can still certify is quoted with the arc.

/// SERIALTX — **the ceiling on what one `_print` may put on the wire with interrupts MASKED**: one
/// 16550 transmit FIFO.
///
/// ### Why a FIFO and not a byte budget
/// [`DRAIN_BYTE_BUDGET`] is a COST ceiling for an unmasked drain — one 60 Hz frame of UART, chosen
/// against the compositor. This is a different question: what a core may spend while it cannot be
/// preempted and runs no service pass. Sixteen bytes is the 16550's whole transmit FIFO, so a write
/// of that size is one `out` burst into hardware that has already made room, and the poll of LSR
/// bit 5 in front of it is the only thing that can stall — 16 x 86.8 us = **1.39 ms worst case**,
/// against 260 B = 22.6 ms for a capped drain and 4 352 B = 377.8 ms for the whole ring.
///
/// ### It is a FALLBACK, not the path
/// `arch::x86_64::serial::_print` emits NOTHING under the mask: it stages its line and drains with
/// interrupts ENABLED. This budget governs the one case it cannot: a print that arrives already
/// masked — from an interrupt handler, an exception, or inside another subsystem's
/// `without_interrupts` — where re-enabling is not the console's to do. Such a print still owes the
/// ring forward progress (a machine whose only prints come from ISRs must not stop draining), so it
/// takes one FIFO and leaves the rest. [`sertx_selftest`] asserts the unmasked path spends zero of
/// this budget, which is what makes the number a fallback rather than the design.
pub const MASKED_BYTE_BUDGET: usize = 16;

// ── THE MASKED-BUDGET TRUTH TABLE: checked by the compiler, both arches, every `./arroyo check` ──
const _: () = assert!(
    MASKED_BYTE_BUDGET < DRAIN_BYTE_BUDGET,
    "the masked fallback must cost strictly less than an unmasked capped drain, or it is not a fallback"
);
const _: () = assert!(
    drain_may_continue(0, MASKED_BYTE_BUDGET),
    "a masked drain must still always take its first line, however wide: the ring may not wedge"
);
const _: () = assert!(
    !drain_may_continue(MASKED_BYTE_BUDGET, MASKED_BYTE_BUDGET),
    "one FIFO spent exactly is one FIFO spent: stop, and leave the rest to an unmasked owner"
);
const _: () = assert!(
    !drain_may_continue(260, MASKED_BYTE_BUDGET),
    "SO31's capped drain (192 + 68 B = 22.6 ms) is far past one FIFO: a masked print must not take it"
);

/// SERIALTX — [`drain`] bounded at ONE hardware FIFO ([`MASKED_BYTE_BUDGET`]), for the one context
/// that cannot unmask: a print that arrived with interrupts already off.
///
/// Same contract, same order and same accounting as [`drain`] and [`drain_capped`]; only the budget
/// differs. Deliberately NOT charged to the SERWIRE odometer: that instrument's stated claim is that
/// it measures `drain_capped` and nothing else (SO45), and folding a second spelling into it would
/// make `[serwire] drain_us` a number about two different budgets.
pub fn drain_fifo<F: FnMut(&str)>(emit: F) {
    drain_into(emit, &EMITTED, true, MASKED_BYTE_BUDGET);
}

/// SERIALTX — how many prints the span covered.
static TX_N: AtomicU64 = AtomicU64::new(0);
/// SERIALTX — total cycles spent inside `_print`'s `without_interrupts` region.
static TX_MASKED_CYC: AtomicU64 = AtomicU64::new(0);
/// SERIALTX — the single longest masked region of the span, in cycles. This is the number B146's
/// `pass_period_us_max=` is a claim about: a core inside this span runs no service pass.
static TX_MASKED_MAX: AtomicU64 = AtomicU64::new(0);
/// SERIALTX — cycles spent in the ring drain ([`drain_capped`] / [`drain_fifo`]).
static TX_DRAIN_CYC: AtomicU64 = AtomicU64::new(0);
/// SERIALTX — cycles spent emitting this print's OWN line directly at the UART. **The term nobody
/// had measured**, and the one the x86 fix drives to zero by routing every line through the ring.
static TX_EMIT_CYC: AtomicU64 = AtomicU64::new(0);
/// SERIALTX — cycles spent in SERWIT-1B's bounded contended-lock retry.
static TX_SPIN_CYC: AtomicU64 = AtomicU64::new(0);
/// SERIALTX — cycles spent in the four POST-MASK taps (fbcon, the FTDI mirror, `tste`, the flight
/// recorder). On a machine with no 16550 this is the only term that can be non-trivial, so a census
/// that omitted it would acquit the console on the one board the arc was commissioned for.
static TX_TAPS_CYC: AtomicU64 = AtomicU64::new(0);
/// SERIALTX — the single longest post-mask tap span of the span, in cycles.
static TX_TAPS_MAX: AtomicU64 = AtomicU64::new(0);
/// SERIALTX — bytes this transport put at a UART with interrupts ENABLED.
static TX_B_UNMASKED: AtomicU64 = AtomicU64::new(0);
/// SERIALTX — bytes this transport put at a UART with interrupts MASKED. **The quantity the whole
/// arc is about.** Bounded by [`MASKED_BYTE_BUDGET`] per masked print on the fixed arch; a reading
/// that tracks the line width instead convicts the emission path.
static TX_B_MASKED: AtomicU64 = AtomicU64::new(0);

/// SERIALTX — charge the BYTES of one sink write, classified by the interrupt flag **as it actually
/// stands at the write**, never by which code path the author believed they were on.
///
/// That distinction is the whole soundness of the instrument. A print that arrives from an interrupt
/// handler is masked without `_print` having masked anything, and its bytes cost the machine exactly
/// what a self-masked print's do; a census keyed on the call site would file them under "unmasked"
/// and read clean while the pass period collapsed. It is also what makes the go-red one edit: move
/// the drain back inside `without_interrupts` and these same bytes re-file themselves as masked.
#[inline]
pub fn tx_note_bytes(n: usize) {
    if crate::arch::irqs_masked() {
        TX_B_MASKED.fetch_add(n as u64, Ordering::Relaxed);
    } else {
        TX_B_UNMASKED.fetch_add(n as u64, Ordering::Relaxed);
    }
}

/// SERIALTX — charge one `_print`. Relaxed throughout and for SERWIRE's reasons: this runs on the
/// print path, may not block, allocate, print or take a lock, and the cells are a span total read by
/// one consumer long afterwards.
#[inline]
/// `masked_sum` is every masked region this print entered and `masked_max` is its LONGEST SINGLE
/// one; they differ only on a back-pressured print, which re-enters the mask once per turn. The two
/// are charged separately because they answer different questions: the sum is what the print cost
/// the machine, the max is how long one core went un-preemptible — and it is the max that B146's
/// `pass_period_us_max=` is downstream of. Folding the sum into the high-water cell would report a
/// contiguous dark window that never happened.
pub fn tx_charge(masked_sum: u64, masked_max: u64, drain_cyc: u64, emit_cyc: u64, spin_cyc: u64) {
    TX_N.fetch_add(1, Ordering::Relaxed);
    TX_MASKED_CYC.fetch_add(masked_sum, Ordering::Relaxed);
    TX_MASKED_MAX.fetch_max(masked_max, Ordering::Relaxed);
    TX_DRAIN_CYC.fetch_add(drain_cyc, Ordering::Relaxed);
    TX_EMIT_CYC.fetch_add(emit_cyc, Ordering::Relaxed);
    TX_SPIN_CYC.fetch_add(spin_cyc, Ordering::Relaxed);
}

/// SERIALTX — charge the post-mask tap block of one `_print`.
#[inline]
pub fn tx_charge_taps(cyc: u64) {
    TX_TAPS_CYC.fetch_add(cyc, Ordering::Relaxed);
    TX_TAPS_MAX.fetch_max(cyc, Ordering::Relaxed);
}

/// SERIALTX — drain the census: every cell swapped to zero so the next reading is a SPAN and not a
/// running total. Order matches the `[sertx]` line.
fn tx_take() -> (u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) {
    (
        TX_N.swap(0, Ordering::Relaxed),
        TX_MASKED_MAX.swap(0, Ordering::Relaxed),
        TX_MASKED_CYC.swap(0, Ordering::Relaxed),
        TX_DRAIN_CYC.swap(0, Ordering::Relaxed),
        TX_EMIT_CYC.swap(0, Ordering::Relaxed),
        TX_SPIN_CYC.swap(0, Ordering::Relaxed),
        TX_B_UNMASKED.swap(0, Ordering::Relaxed),
        TX_B_MASKED.swap(0, Ordering::Relaxed),
        TX_TAPS_MAX.swap(0, Ordering::Relaxed),
        TX_TAPS_CYC.swap(0, Ordering::Relaxed),
    )
}

/// Cycles to whole microseconds against the ledger's own clock. `0` when the rate is not known:
/// `bootpace::origin_hz` returns 0 before calibration, and fabricating a microsecond out of an
/// unknown rate is what that function's own comment forbids. The `[sertx]` line therefore prints
/// `hz=` and the raw cycle pair beside the microseconds, so a reader can always tell a real zero
/// from an un-calibrated one.
#[inline]
fn cyc_to_us(cyc: u64) -> u64 {
    let hz = crate::bootpace::origin_hz();
    if hz >= 1_000_000 {
        cyc / (hz / 1_000_000)
    } else {
        0
    }
}

/// SERIALTX — the rollup cadence, in milliseconds of `arch::ms()`.
///
/// Ten seconds, which is `[pstrip]`'s cadence and the one this fleet's readers already have an eye
/// for (LAWS §5). It is deliberately not per-print and not per-window: EHCIDARK's own rollup constant
/// exists because "a census that printed per dark window would print hardest exactly when the console
/// is already the problem", and a transmit-cost census has that failure mode twice over — every line
/// it prints is a line it then charges itself for.
const SERTX_PERIOD_MS: u64 = 10_000;

/// `arch::ms()` at the last rollup. `u64::MAX` = never, which makes the FIRST poll print
/// unconditionally: a capture that ends before ten seconds of main loop must still carry the token.
static SERTX_LAST_MS: AtomicU64 = AtomicU64::new(u64::MAX);

/// SERIALTX — the `[sertx]` rollup, on the cadence above. Called from [`mirror_service`], whose
/// contract (IF=1, no locks held, not a print context) is exactly what this needs.
///
/// Every field, and what a reader does with it:
///
/// | field | reading |
/// |---|---|
/// | `prints` | the span's denominator. `prints=0` means the console was silent, not that it was cheap. |
/// | `masked_us_max` | the longest single interrupt-masked `_print` region. **This is the term B146's `pass_period_us_max=` is downstream of**; a core inside it runs no service pass. |
/// | `masked_us_mean` | the same span averaged. A mean near the max is a steady cost; a max orders above the mean is a tail, which is the shape a console burst makes. |
/// | `drain_us` | of that, the ring drain — SO29's object, capped at `DRAIN_BYTE_BUDGET`. Comparable with `[serwire] drain_us`, which measures the same drains from the other end. |
/// | `emit_us` | of that, this print's OWN line written byte-by-byte at the UART. **Zero is the fixed shape**: the line goes through the ring and an unmasked owner emits it. Non-zero says the arch still emits synchronously. |
/// | `spin_us` | of that, SERWIT-1B's bounded backpressure turns on a full ring. |
/// | `bytes` | bytes this transport put at a 16550 during the span, masked and unmasked together. |
/// | `masked_b` | of those, the bytes written with interrupts off — the currency of the dark window, at 86.8 us each. Bounded by `MASKED_BYTE_BUDGET` per masked print. **NON-ZERO ON A BUSY SPAN BY DESIGN**, and said here because the field invites the opposite reading: the invariant that a `_print` emits ZERO bytes behind the mask is [`sertx_selftest`]'s, asserted on the `:: SERIALTX: … masked_b=0 … -> PASS ::` line, not on this one. SERTXPIN's `masked_b=0` in the spec pin therefore asserts only that SOME span in the boot reached zero — which pre-SERIALTX no span with `prints>0` could, because every print wrote its own line synchronously under the mask. ⚠ SAME-LINE fold. |
/// | `taps_us` / `taps_us_max` | the four POST-MASK mirrors. On a machine with no 16550 this is the only term that can be large, so it is reported beside the masked one rather than folded into it. |
/// | `tap_max` / `tap_sum` | TAPSMAX — the SAME two quantities, BY TAP: `fbcon:<us>,ftdi:<us>,tste:<us>,rec:<us>`. `taps_us_max=` is one number over four sinks and so cannot name a suspect; this pair does. Read `tap_max` first — a dark window is a MAXIMUM — and read `tap_sum` beside it to tell a steady cost from a tail, exactly as `masked_us_mean` is read against `masked_us_max`. `rec` is the `flightrec` tap (`UNAOS.LOG`). Each is a LOWER BOUND under multi-core contention, by [`TapCounters::charge_span`]'s stated one-sidedness. SERTXPIN (rmbp-ledger B174) — **this pair is PINNED, and until B174 nothing on any lane pinned any of this line** (B161 recorded the gap): `scripts/specs/x86-default.spec` and `x86-wc.spec` each REQUIRE the whole `[sertx]` shape with `tap_max=`/`tap_sum=` asserted as a FOUR-NAME ORDERED TABLE, character for character in the names and the commas, because the order is [`taps`]' order and that is what lets a reader line them up against the `:: SERWIT-2 tap …:` lines with no lookup. Every NUMBER is left open — they are wall on a shared bench. Anyone adding, dropping or reordering a tap re-pins both specs in the same commit. ⚠ SAME-LINE fold. |
/// | `sink` | which transports were live at the rollup. `ftdi` on the bench rMBP (no 16550 — SERWIT-1D), `uart` under QEMU, `both` on a machine carrying both. |
/// | `hz` | the rate the microseconds were derived at. `hz=0` means UNKNOWN, every `_us` field reads 0 for that reason alone, and only the `_cy` pair is evidence. |
pub fn tx_rollup() {
    let now = crate::arch::ms();
    let last = SERTX_LAST_MS.load(Ordering::Relaxed);
    if last != u64::MAX && now.wrapping_sub(last) < SERTX_PERIOD_MS {
        return;
    }
    SERTX_LAST_MS.store(now, Ordering::Relaxed);
    let (n, mmax, msum, drain, emit, spin, b_un, b_m, tmax, tsum) = tx_take(); if !crate::census::on(crate::census::SERTX) { return; } // QUIETBOOT (R80): a census, OFF until `census start`.
    // TAPSMAX — the same span, decomposed by tap. Taken in `taps()`' order (fbcon, ftdi, tste,
    // flightrec), which is also the order `_print` calls them in on both arches, so a reader can
    // line `tap_max=` up against the `:: SERWIT-2 tap …` lines without a lookup.
    let tc = tap_cost_take();
    let uart = !uart_absent() && UART_RESOLVED.load(Ordering::Relaxed);
    let cable = crate::drivers::xhci::ftdi::is_live();
    let sink = match (uart, cable) {
        (true, true) => "both",
        (true, false) => "uart",
        (false, true) => "ftdi",
        (false, false) => "none",
    };
    serial_println!(
        "[sertx] prints={} masked_us_max={} masked_us_mean={} drain_us={} emit_us={} spin_us={} \
         bytes={} masked_b={} fifo_b={} taps_us={} taps_us_max={} \
         tap_max=fbcon:{},ftdi:{},tste:{},rec:{} tap_sum=fbcon:{},ftdi:{},tste:{},rec:{} \
         sink={} hz={} masked_cy_max={} masked_cy_sum={}",
        n,
        cyc_to_us(mmax),
        cyc_to_us(if n == 0 { 0 } else { msum / n }),
        cyc_to_us(drain),
        cyc_to_us(emit),
        cyc_to_us(spin),
        b_un + b_m,
        b_m,
        MASKED_BYTE_BUDGET,
        cyc_to_us(tsum),
        cyc_to_us(tmax),
        cyc_to_us(tc[0].0),
        cyc_to_us(tc[1].0),
        cyc_to_us(tc[2].0),
        cyc_to_us(tc[3].0),
        cyc_to_us(tc[0].1),
        cyc_to_us(tc[1].1),
        cyc_to_us(tc[2].1),
        cyc_to_us(tc[3].1),
        sink,
        crate::bootpace::origin_hz(),
        mmax,
        msum
    );
}

/// Has the lazy `SERIAL1`/`SERIAL_PORT` probe resolved yet? [`uart_absent`] is deliberately
/// conservative — it answers `false` while the answer is unknown — so `!uart_absent()` alone would
/// print `sink=uart` on a machine that has not yet looked. The `[sertx]` line needs the third value.
pub static UART_RESOLVED: AtomicBool = AtomicBool::new(false);

/// Record that the arch's UART probe has run. Called from `arch::serial::_print` at the one site that
/// resolves the tri-state.
#[inline]
pub fn note_uart_resolved() {
    UART_RESOLVED.store(true, Ordering::Relaxed);
}

// ── SERIALTX's fixture — the emission is OUTSIDE the mask, and the proof is in BYTES ─────────────
//
// ### What it asserts, and why bytes rather than cycles
//
// The property the fix buys is "a print emits nothing at the UART while interrupts are masked". A
// cycle bound would express that too, and it would be a flake: the number depends on the host's TSC
// rate, on TCG's instruction timing and on whatever else the box is compiling. Bytes are exact, they
// are the currency the UART charges (86.8 us each), and [`tx_note_bytes`] classifies them by the
// interrupt flag AS IT STANDS at the write — so the assertion is about the machine's actual state
// and not about which function the author thought they were in.
//
// Both directions are asserted on the live ring and the live policy, in the order `_print` runs them:
//
//     stage SERTX_FILL lines of SERTX_LINE_B        ->  8 x 67 B staged
//     one real `serial_println!` through `_print`   ->  unmasked_b = 201 (3 lines: 0,67,134 < 192)
//                                                       masked_b   = 0
//
// 201 B is `DRAIN_BYTE_BUDGET - 1 + SERTX_LINE_B` rounded to whole lines — the SAME arithmetic
// DRAINCAP and SERWIRE assert, read through a third set of counters, so all three convict each other
// if any drifts. `unmasked_b == want` is what stops a zero from acquitting on no evidence: an
// instrument that had simply come unwired would read 0 on BOTH terms and this fixture reds.
//
// ### The go-red, and it is ONE edit
//   * THE REALISTIC ONE — restore the synchronous emission by moving `arch::x86_64::serial::_print`'s
//     drain-owner block back inside `interrupts::without_interrupts`. The same sink then runs with
//     IF=0, `tx_note_bytes` files its 201 bytes as MASKED, and the verdict is
//     `:: SERIALTX: FAIL — … masked_b=201 …`. `[sertx] masked_us_max=` goes back to the line cost in
//     the same run, which is the census half of the same proof.
//   * THE UNWIRED ONE — delete the `tx_note_bytes` call from the drain sink. `unmasked_b=0` where the
//     fill provably went out, and the verdict is FAIL for the OTHER clause.
//
// ### Why x86_64 only
// Because the fix is x86_64 only. `arch::aarch64::serial::_print` still writes its own line under the
// mask, and this arc measures that arch rather than changing it (B154). A fixture that ran there
// would be REQUIRING a limitation — the shape LAWS §5 calls upside down — and its green would certify
// that the second milestone has not been done. The aarch64 evidence is the `[sertx]` census line
// itself, where `emit_us` is non-zero and `masked_b` tracks the line width.

/// Width of one SERIALTX fill line, `"[sertx] fill NN " + DRAINCAP_PAD + "\n"`: 16 + 48 + 1 = 65.
const SERTX_LINE_B: usize = 16 + 48 + 1;
/// How many lines the fixture stages: more than one [`DRAIN_BYTE_BUDGET`], less than the ring.
const SERTX_FILL: usize = 8;
/// What one capped drain must emit from that fill: whole lines while `paid < DRAIN_BYTE_BUDGET`.
/// 0, 65 and 130 are all under 192; 195 is not. Three lines.
const SERTX_WANT_B: usize = 3 * SERTX_LINE_B;

const _: () = assert!(
    SERTX_LINE_B <= SLOT_LEN,
    "a fixture fill line must not truncate, or the byte count it asserts on is not the one staged"
);
const _: () = assert!(
    SERTX_FILL * SERTX_LINE_B > DRAIN_BYTE_BUDGET + SERTX_LINE_B,
    "the fill must outlast one capped drain, or capped and uncapped are indistinguishable"
);
const _: () = assert!(
    SERTX_FILL < SLOTS,
    "the fill must fit the ring without back-pressure, or `filled` is not SERTX_FILL"
);
const _: () = assert!(
    SERTX_WANT_B == 3 * SERTX_LINE_B
        && 2 * SERTX_LINE_B < DRAIN_BYTE_BUDGET
        && SERTX_WANT_B >= DRAIN_BYTE_BUDGET
        && SERTX_WANT_B <= DRAIN_BYTE_BUDGET + SERTX_LINE_B,
    "SERTX_WANT_B is THREE lines only while two fit the budget, three do not, and the third is the \
     one line allowed to straddle it (DRAIN_BYTE_BUDGET's stated bound). Change either constant and \
     this row re-derives the count for you instead of letting the fixture assert a stale number"
);

#[cfg(all(target_arch = "x86_64", feature = "witness"))]
static SERTX_DONE: AtomicBool = AtomicBool::new(false);

/// SERIALTX, once per boot. Called from [`mirror_service`] LAST OF ALL: it fills the ring and empties
/// it again (PWRDRAIN's reason), it zeroes its own census span on entry so it inherits no earlier
/// traffic (SERWIRE's reason), and unlike SINKDRAIN it reads no other ring's tail, so nothing it does
/// can be measured by a fixture that has already run.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
fn sertx_selftest() { if crate::tests::defer_polled("serialtx", sertx_body, &SERTX_DONE) { return; } sertx_body() } #[cfg(all(target_arch = "x86_64", feature = "witness"))] fn sertx_body() { // BOOTVERDICTS2 (rmbp-ledger B616, R80): the poll registers `tests serialtx` and returns; the body runs when `tests` runs it (and from this poll, once, under `tests-at-boot`). LINE-NEUTRAL fold onto the signature line, before its first `//`: the body keeps its lines.
    if SERTX_DONE.swap(true, Ordering::Relaxed) && cfg!(feature = "tests-at-boot") {
        return;
    }
    if uart_absent() {
        serial_println!(
            ":: SERIALTX: SKIP — no 16550 on this machine, so no byte of this transport reaches a \
             wire masked or unmasked (SERWIT-1D); the one-FIFO budget is asserted at compile time \
             and the `[sertx]` census still reports the post-mask taps, which are that board's only \
             carrier ::"
        );
        return;
    }
    let mut got = [0u64; 6];
    let want = [SERTX_FILL as u64, 1, 0, SERTX_WANT_B as u64, 0, 0];
    let quiet = alone(|| {
        let lost = DROPPED.load(Ordering::Relaxed);
        // Open a span of this fixture's own: everything the boot printed so far is not the question.
        let _ = tx_take();
        let filled = (0..SERTX_FILL).filter(|i| try_stage(format_args!("[sertx] fill {:02} {}\n", i, DRAINCAP_PAD))).count() as u64;
        // ONE real print through the live `_print`, from this IF=1 context. It stages its own line and
        // drains the fill as the unmasked owner — which is the whole claim.
        serial_println!("[sertx] probe");
        let (n, _, _, _, emit, _, b_un, b_m, _, _) = tx_take();
        // Leave the ring as it was found, and do not charge the residue to the window just scored.
        drain(draincap_wire);
        let _ = tx_take();
        got = [filled, n, b_m, b_un, emit, DROPPED.load(Ordering::Relaxed) - lost];
        filled + 1
    });
    // Not one byte that `_print` put on the wire was written behind a mask.
    alone_verdict("SERIALTX: filled,prints,masked_b,unmasked_b,own_line_cyc,dropped", quiet, &got, &want);
}

/// SERIALTX (rmbp-ledger B154) — **the main loop's flush of the staging ring.**
///
/// ### Why it exists
/// "A deferred line is not a lost one only for as long as there is a NEXT PRINT" is the sentence
/// PWRDRAIN is built on, and B154 made it load-bearing one layer earlier. Before that arc a `_print`
/// wrote its OWN line directly at the UART, so the last line of a burst always reached the wire on the
/// print that produced it; now every line goes through the ring and leaves on a capped drain, so the
/// tail of a burst can outlive the print that queued it by one drain. On a machine that then goes
/// quiet — the end of a boot ladder, a capture's last rungs, a fixture's final `-> PASS` — "the next
/// print" may be a long way off, and a verdict sitting in a ring is indistinguishable from a fixture
/// that never ran. That is exactly the confusion `docs/dev/LAWS.md`'s "the wire may not lose lines"
/// exists to forbid.
///
/// ### Why HERE and nowhere else
/// [`mirror_service`]'s contract is already the one this needs and is already met on both arches:
/// IF=1, no locks held, not a print context, reached from the main loop (x86 via
/// `flight_recorder::service`'s first statement, aarch64 via the BSP loop and `pump_usb_into_gui`).
/// Putting the flush here needs no line in the timer ISR and none in `main.rs` — the two owners the
/// B154 brief named and STOP-reported — and it makes the main loop a second, clock-independent drain
/// owner beside "whichever core prints next".
///
/// ### What it costs, and what it is not
/// One `try_lock` and at most `DRAIN_BYTE_BUDGET` bytes per poll, with interrupts ENABLED, on a path
/// that is already polling four tap ledgers. It is NOT the panic path (which keeps its uncapped
/// synchronous [`drain`]) and NOT a power verb (which keeps [`power_drain`]); both of those own a
/// machine that has no next anything, and this one is the ordinary case where there simply has not
/// been a print for a while.
///
/// aarch64 (SERIALLINELOSS, SR10273): masked, `SERIAL_PORT.try_lock`, one capped drain through the guard
/// (`residual_drain_arm`, file tail). Since masked prints hand off to `_print`, an unmasked line can find the
/// UART held by one and be staged with no later print to carry it; metal media builds run no census to flush it.
/// The Jetson never calls `mirror_service` (orin-queue SO41), so a staged last line there waits for the next print.
#[inline]
pub fn residual_drain() {
    #[cfg(feature = "witness")]
    if ALONE.load(Ordering::Acquire) {
        return;
    }
    #[cfg(target_arch = "x86_64")]
    {
        let _ = crate::arch::serial::drain_owner();
    } #[cfg(target_arch = "aarch64")] residual_drain_arm(); // SERIALLINELOSS (SR10273, condition 7). LINE-NEUTRAL, code before the comment.
}

// BOOTVERDICTS (rmbp-ledger B472, R80) — TAIL-APPENDED. SERWIT-2 is an accounting AUDIT, so it is a test:
// the first mirror poll REGISTERS `tests serwit2` instead of printing the verdict under the setter (flight
// 25 printed it at line 215). Under `tests-at-boot` `register` runs it at the old site, as before.
fn serwit2_arm() {
    static ARMED: AtomicBool = AtomicBool::new(false);
    if !ARMED.swap(true, Ordering::AcqRel) {
        crate::tests::register("serwit2", serwit2_selftest);
    }
}

/// `tests serwit2`: the SERWIT-2 conservation verdict over every line the taps have carried so far.
pub fn serwit2_selftest() {
    MIRROR_VERDICT_DONE.store(false, Ordering::Relaxed);
    mirror_verdict_once();
}

// SR9859 (L2-WEDGE) — TAIL-APPENDED. THE RING HAS ONE CONSUMER, AND THE RING NOW ENFORCES IT.
//
// ### The defect
// `drain_into` reads `TAIL`, emits the slot, stores `EMPTY` and then `TAIL = tail + 1` — correct only while
// exactly one core drains at a time. The stated invariant was "the drainer is unique because draining
// requires holding the UART Mutex", and nothing enforced it: the DRAINCAP, SERWIT-1B, PWRDRAIN, S5DRAIN,
// SINKDRAIN, SERWIRE and SERIALTX fixtures, `power_drain` and `acpi_power::reboot` all drain WITHOUT the
// UART Mutex, while since SERIALTX (`d381b3dd9`) every x86 line goes through this ring and any core's
// `drain_owner` drains it UNMASKED, so it can be preempted between its `TAIL` load and its `TAIL` store.
// Two consumers then emit the same slot (the plain x86 lane's capture shows it torn: `[draincap] fill 01
// 0123456789ABCDEF012[draincap] fill 01 …`), and the late one stores a STALE `TAIL` behind slots the other
// already emptied. From that store on the drain stops at an `EMPTY` slot on every pass ("a writer is
// mid-publish"), `HEAD - TAIL >= SLOTS` refuses every stage, and every line spends its
// `BACKPRESSURE_SPINS` and is lost: the capture is `[serial] dropped 1 lines … depth 64` and nothing else,
// for as long as QEMU runs. Not a deadlock and not a livelock of any lock: a consumer stopped for good by
// a rewound cursor, and producers that correctly give up on it.
//
// ### The fix
// One token, taken by `drain_into` before it touches `TAIL` and released when it is done, so the
// single-consumer property holds whoever calls it. A capped drain (`drain_capped`, `drain_fifo`, the
// SERWIRE odometer) that finds the token held returns at once: the holder is draining, nothing is lost,
// and the remainder rides the next print — the same outcome as losing `SERIAL1.try_lock`. The uncapped
// spelling (`drain`, `discard_staged`: the panic hatch, the power verbs, the fixtures' own drains) owes its
// reader every staged byte, so it waits for the holder, bounded by `BACKPRESSURE_SPINS` — this file's one
// bounded-wait magnitude — and then gives up rather than hang the verb. In panic mode the token is
// bypassed: the panic hatch is sole owner of a dying machine by the module's own contract, and the token
// may be held by the very core that died.
static DRAINER: AtomicBool = AtomicBool::new(false);

/// The ring's consumer token (SR9859). `.0` is whether this value took it (false only in panic mode).
struct Drainer(bool);

impl Drainer {
    /// Take the token; `wait` = the uncapped spelling, which waits for the holder, bounded.
    fn take(wait: bool) -> Option<Drainer> {
        if in_panic_mode() {
            return Some(Drainer(false));
        }
        let mut spins = 0u32;
        loop {
            if DRAINER.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_ok() {
                return Some(Drainer(true));
            }
            if !wait || spins >= BACKPRESSURE_SPINS {
                return None;
            }
            spins += 1;
            core::hint::spin_loop();
        }
    }
}

impl Drop for Drainer {
    fn drop(&mut self) {
        if self.0 {
            DRAINER.store(false, Ordering::Release);
        }
    }
}

// ---- SERIALLINELOSS (LEDGER SR10273): the lost line's tag, and the aarch64 residual drain (tail block) ----

/// The tag (`serial_line::tag_key`, up to 8 bytes packed little-endian, 0 = none) of the last line
/// [`defer_contended`] wrote off. Last writer wins; read only by [`report_losses`]' marker.
static LOST_TAG: AtomicU64 = AtomicU64::new(0);

/// Record the tag of a line that is being written off. Formats the first 16 bytes of `args` into a stack
/// buffer: no allocation, no lock, no print. Runs inside `_print`'s masked region on both arches.
fn note_lost_tag(args: fmt::Arguments) {
    let mut head = [0u8; 16];
    let mut w = BoundedWriter { buf: head.as_mut_ptr(), cap: head.len(), n: 0, truncated: false };
    let _ = w.write_fmt(args);
    let n = w.n;
    LOST_TAG.store(crate::serial_line::tag_key(&head[..n]), Ordering::Relaxed);
}

/// Render [`LOST_TAG`] for the marker: ASCII graphic bytes only, stopping at the first 0 byte; any other
/// byte (a cut multi-byte char among them) becomes `?`; an unknown tag is `?`. Always valid UTF-8.
fn lost_tag_str(out: &mut [u8; 8]) -> &str {
    let k = LOST_TAG.load(Ordering::Relaxed).to_le_bytes();
    let mut n = 0usize;
    for &c in k.iter() {
        if c == 0 {
            break;
        }
        out[n] = if c.is_ascii_graphic() { c } else { b'?' };
        n += 1;
    }
    if n == 0 {
        out[0] = b'?';
        n = 1;
    }
    core::str::from_utf8(&out[..n]).unwrap_or("?")
}

/// aarch64 arm of [`residual_drain`]: the shape of `arch/aarch64/serial.rs`'s own drain, masked so an IRQ on
/// this core never meets a `SERIAL_PORT` holder it interrupted; `try_lock`, so a held UART means its holder
/// drains. Capped ([`drain_capped`]): this is the ordinary main-loop case, not a dying machine.
#[cfg(target_arch = "aarch64")]
fn residual_drain_arm() {
    crate::arch::without_interrupts(|| {
        if let Some(mut guard) = crate::arch::serial::SERIAL_PORT.try_lock() {
            crate::serial_ring::drain_capped(|s: &str| {
                tx_note_bytes(s.len());
                #[cfg(feature = "logts")]
                {
                    let _ = crate::logts::PrefixWriter { inner: &mut *guard }.write_str(s);
                }
                #[cfg(not(feature = "logts"))]
                {
                    let _ = guard.write_str(s);
                }
            });
        }
    });
}

// ---- SERALONE (LEDGER SR11005): a test that counts this ring's bytes counts only its own ----

/// Set while such a test counts: the main loop's flush ([`residual_drain`]) stands aside.
#[cfg(feature = "witness")]
static ALONE: AtomicBool = AtomicBool::new(false);

/// Run `round` (it answers how many lines it staged) until one round had the ring to itself: empty and undrained at
/// its start, and no line but its own staged before its end. Another task's print makes the round say nothing about
/// the drain, so it is run again; `false` = eight rounds, none alone. The figures of the first round alone are judged
/// as they are: a wrong count there is a failure, not a reason for another round.
#[cfg(feature = "witness")]
fn alone(mut round: impl FnMut() -> u64) -> bool {
    ALONE.store(true, Ordering::Release);
    let quiet = (0..8).any(|_| {
        drain(draincap_wire);
        let head = HEAD.load(Ordering::Acquire);
        let empty = TAIL.load(Ordering::Acquire) == head && !DRAINER.load(Ordering::Acquire);
        let n = round();
        empty && HEAD.load(Ordering::Acquire) == head + n
    });
    ALONE.store(false, Ordering::Release);
    quiet
}

#[cfg(feature = "witness")]
fn alone_verdict(what: &str, quiet: bool, got: &[u64], want: &[u64]) {
    let word = if !quiet { "NOT RUN reason=others-printed" } else if got == want { "PASS" } else { "FAIL" };
    serial_println!(":: {}={:?} want={:?} -> {} ::", what, got, want, word);
}
