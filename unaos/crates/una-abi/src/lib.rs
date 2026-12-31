// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-UnaOS-programs-note
// Copyright (C) 2026 The Architect & Una
//
// =================================================================================================
// una-abi — THE UnaOS syscall ABI, declared exactly once.
// =================================================================================================
//
// WHY THIS CRATE EXISTS. The syscall number/layout table used to be declared EIGHT times: once in
// `arch/x86_64/syscall.rs`, once in `arch/aarch64/syscall.rs`, and again — partially, each crate
// re-typing the subset it happened to use — in `user-vug`, `user-stat`, `user-pulse`,
// `user-blob/midden.rs`, and as bare asm immediates in `user-blob`, `user-elf`, `user-blob-x86`.
// `arroyo`'s own USER_CHECK_MATRIX note names those crates "exactly where a syscall-number or stub
// drift between arches can hide". It had already happened (ledger below). Nothing in the build
// could catch it, because nothing compared the copies.
//
// Now there is one copy. Both kernels and every ring-3 program import it, so a number or a flag
// cannot mean two things at once: a divergence becomes a type error or a deliberate, documented
// per-arch `cfg` in THIS file, where a reviewer can see both halves at the same time.
//
// WHAT BELONGS HERE. Only what crosses the privilege boundary: syscall numbers, sub-op and flag
// encodings ring 3 passes in, the packed layouts ring 3 reads back, and shared magic values (wire
// tags, sentinel exit statuses, key codes). Kernel-internal bookkeeping (object-table `KIND_*`,
// handle rights *storage*, per-fixture counters) stays in the kernel — it is not ABI.
//
// WHAT IS NOT DECIDED HERE. Which verbs an arch actually IMPLEMENTS. A number means the same verb
// everywhere; whether a given kernel answers it or falls to `-ENOSYS` is that kernel's business and
// is recorded in the per-number notes. Reserving a number on both arches is what keeps a later
// implementation from colliding with something else.
//
// NO DEPENDENCIES, and nothing but `const`/`const fn`: this crate is linked into flat EL0 blobs
// whose 4 KiB page budget `arroyo kernel8` asserts per blob, so it must contribute zero bytes.
//
// -------------------------------------------------------------------------------------------------
// DIVERGENCE LEDGER — what the eight copies had already drifted to, and how the freeze resolved it.
// The rule applied throughout: the KERNEL's current behaviour is the truth, because the ring-3
// binaries in this tree are built against it and run on metal today.
//
//  D1. `SYS_GETINFO`'s `ticks` FIELD HAD TWO DIFFERENT UNITS, and the two arch-neutral programs that
//      read it assumed OPPOSITE ones. The x86 kernel fills it from `arch::ticks()`, calibrated to
//      `apic::TICK_HZ` = 1000 Hz — one tick is one millisecond. The aarch64 kernel fills it from
//      `timer::ticks()`, the 250 Hz scheduler tick. Both are shipped behaviour and neither moves.
//      But `user-vug` hard-coded `const TICK_HZ: u32 = 250` and divided its frame count by it, so
//      every fps figure VUG-X86.ELF has ever drawn on the x86 panel was 4x LOW (and its
//      "once per second" refresh fired four times a second); while `user-pulse` named the same field
//      `ms` and took `ms % BREATH_MS` against a 3000-MILLISECOND period, so PULSE.ELF's liveness
//      breath on the Pi sweeps in 12 s, not the 3 s its own comment claims. Same field, same build
//      of the same source, opposite errors on opposite arches — the exact silent-wrong-value class.
//      RESOLVED: `GETINFO_TICK_HZ` below is the one declaration of the rate, `cfg`-selected per
//      target arch to match each kernel exactly; `getinfo_ticks_to_ms` converts. Callers ask the ABI
//      instead of guessing. No kernel behaviour changed.
//
//  D2. `SYS_CPUPULSE` (49) is defined and dispatched ONLY by the x86 kernel; the aarch64 kernel does
//      not declare 49 at all — even though the x86 declaration's own comment states the number "is
//      minted on BOTH arches per the shared-numbering law". `user-pulse` is built for both arches
//      (PULSE.ELF and PULSE-X86.ELF) and calls 49 unconditionally. RESOLVED as a RESERVATION: the
//      number lives here for both arches, the aarch64 kernel still answers `-ENOSYS` (its behaviour
//      is the truth and implementing the handler is not this arc), and the divergence is now stated
//      in one place instead of being invisible. `user-pulse` already tolerates the failure.
//
//  D3. The BUS v1 wire header was declared twice — `arch/aarch64/bus.rs` (`BUS_*`) and again in
//      `user-blob/src/midden.rs` (`HDR`, `FRAME_MAX`, `VERB_*`), with midden's copy carrying only the
//      comment "mirrors arch/aarch64/bus.rs byte-for-byte" as its guarantee. Values agreed at the
//      freeze; the guarantee is now structural. RESOLVED: the wire constants live here and both
//      sides import them.
//
//  D4. Sentinel exit statuses and the ELF-1 witness token are kernel-side `const`s matched against
//      immediates hand-written into ring-3 asm (`movz x0, #0x82`, `#0xB5`, `#0x1E`). Values agreed.
//      RESOLVED: declared here, and BOTH sides now name this declaration. The asm blobs were the
//      expected exception — a raw `asm!` immediate cannot be a `use`d path, so the freeze looked
//      like it would have to settle for an `assert!` tripwire beside each one. It did not:
//      `naked_asm!`/`global_asm!` accept `const` OPERANDS, so `user-blob`, `user-blob-x86`,
//      `user-elf`, `owner.rs` and `imp.rs` feed these values (and their syscall numbers) straight
//      out of this crate — `mov x8, #{sys_write}`, `sys_write = const una_abi::SYS_WRITE`. That is
//      strictly stronger than a tripwire: a tripwire DETECTS a divergence, a `const` operand makes
//      one unrepresentable. It is also byte-neutral — every blob objcopies identically to the
//      hand-written immediates, which `arroyo kernel8`'s entry-bytes and page-budget assertions
//      independently confirm.
//
//  Not a divergence, recorded so the next reader does not re-derive it: verbs 3, 6, 19, 20, 24, 25,
//  31, 32 are aarch64-only and 33, 40..=49 are x86-only TODAY. Those are implementation gaps at
//  AGREED numbers, not drift, and every one of them is reserved on both arches below.
// -------------------------------------------------------------------------------------------------

#![no_std]
#![deny(unsafe_code)] // RING3ABI2 (B333): was `forbid`; ONE `#[allow(unsafe_code)]` exists — `args()`, the ring-3 read of the fixed args page (target_os = "none" only, never on the host)
// Every consumer imports a SUBSET. A shared ABI table whose unused half warns would push each caller
// into `#[allow]`s or, worse, into re-declaring only what it needs — the thing this crate exists to
// stop. The table is deliberately complete.
#![allow(dead_code)]

// =================================================================================================
// Calling convention
// =================================================================================================
//
// aarch64: `svc #0`; x8 = number, args x0..x5, return in x0. The kernel's SVC path restores the full
//   x0-x30 + FP register file, so a ring-3 stub may declare its argument registers as plain `in(...)`
//   — see the REGISTER-SURVIVAL INVARIANT note in `user-vug/src/main.rs`.
// x86_64: `syscall`; rax = number, args rdi/rsi/rdx/r10 (SysV order with r10 for arg 4, because
//   `syscall` destroys rcx), return in rax. The kernel's `sysretq` tail SCRUBS rdi/rsi/rdx/r8/r9/r10
//   to zero on EVERY return regardless of arity, and `syscall` itself destroys rcx and r11, so an
//   x86 stub must declare all eight as clobbers whatever its own arity.
//
// A negative return is `-errno`. Every verb that returns a value returns it non-negative, and the
// packed input event deliberately keeps bit 63 clear so it can never be mistaken for one.

// =================================================================================================
// Syscall numbers
// =================================================================================================
//
// 1..=33 is the SHARED block: a number here means the same verb on both arches, whether or not both
// implement it. 40..=49 is the block the x86 socket family was moved into (see `SYS_SOCKET`).
//
// Implementation matrix at the freeze (`Y` = dispatched, `-` = reserved, falls to `-ENOSYS`):
//
//     #   verb                 x86  arm     #   verb                 x86  arm
//     1   WRITE                 Y    Y     18   FGRANT                Y    Y
//     2   EXIT                  Y    Y     19   MSEND                 -    Y
//     3   REPORT                -    Y     20   MRECV                 -    Y
//     4   YIELD                 Y    Y     21   THREAD_SPAWN          Y    Y
//     5   SLEEP_MS              Y    Y     22   THREAD_EXIT           Y    Y
//     6   GETPID                -    Y     23   THREAD_JOIN           Y    Y
//     7   GETINFO               Y    Y     24   FB_MAP                -    Y
//     8   SPAWN                 Y    Y     25   FB_PRESENT            -    Y
//     9   WAIT                  Y    Y     26   FUTEX                 Y    Y
//    10   CAP                   Y    Y     27   INPUT_POLL            Y    Y
//    11   OPEN                  Y    Y     28   INPUT_WAIT            Y    Y
//    12   READ                  Y    Y     29   WIN_CREATE            Y    Y
//    13   XFER                  Y    Y     30   WIN_PRESENT           Y    Y
//    14   RECV                  Y    Y     31   WIN_MOVE              -    Y
//    15   SEEK                  Y    Y     32   WIN_CLOSE             -    Y
//    16   UNLINK                Y    Y     33   WIN_PRESENT_ROWS      Y    -
//    17   CLOSE                 Y    Y     40..=48  socket family     Y*   -
//                                          49   CPUPULSE              Y    -   (D2)
//
//   * the socket family is additionally gated on the `smolnet` kernel feature.
//
// A ring-3 program that calls a `-` verb gets `-ENOSYS` from that arch's dispatcher default arm.
// That is a designed outcome, not a failure mode: `user-vug`'s `present_rows` and its
// `SYS_INPUT_WAIT` park both carry an explicit fallback for exactly this.

/// `SYS_WRITE(fd, buf, len) -> bytes written / -errno`. `fd == 1` is the console; a `File` handle
/// carrying `CAP_WRITE` writes the file. The buffer is bound-checked against the caller's window.
pub const SYS_WRITE: u64 = 1;
/// `SYS_EXIT(status)` — never returns. The scheduler reclaims the task; the LAST thread of an
/// address space tears the slot down.
pub const SYS_EXIT: u64 = 2;
/// `SYS_REPORT(value) -> 0` — the demo accounting channel: hand the kernel a value read out of the
/// caller's own (slot-private) address space, keyed by the calling task's name, so a verdict can
/// check isolation. aarch64 only; x86 routes fixture witnesses by task name through `SYS_EXIT`
/// instead and has never needed it. Reserved on both arches regardless.
pub const SYS_REPORT: u64 = 3;
/// `SYS_YIELD() -> 0` — cooperatively give up the CPU.
pub const SYS_YIELD: u64 = 4;
/// `SYS_SLEEP_MS(ms) -> 0` — a real timed park on both arches. Milliseconds, NOT ticks: each kernel
/// converts through its own `ms_to_ticks`, which is why this argument needs no `GETINFO_TICK_HZ`
/// correction (contrast D1).
pub const SYS_SLEEP_MS: u64 = 5;
/// `SYS_GETPID() -> pid`. aarch64 only; nothing on x86 yet asks for a bare pid that `SYS_GETINFO`
/// does not already carry. Reserved on both arches.
pub const SYS_GETPID: u64 = 6;
/// `SYS_GETINFO(ptr) -> 0 / -EFAULT` — write [`UserInfo`]'s two words to the caller's buffer.
/// **Read [`GETINFO_TICK_HZ`] before touching the `ticks` field**: its unit is per-arch (D1).
pub const SYS_GETINFO: u64 = 7;
/// `SYS_SPAWN() -> child handle / -errno` — load the fixed on-disk program and run it as a CHILD,
/// returning a handle into the CALLER's table (never a raw pid).
pub const SYS_SPAWN: u64 = 8;
/// `SYS_WAIT(handle) -> child exit status / -ECHILD` — block until that child exits.
pub const SYS_WAIT: u64 = 9;
/// `SYS_CAP(op, ...) -> op-specific / -errno` — operate on the caller's own handle table as
/// capabilities. `op` is one of [`CAP_OP_GRANT`], [`CAP_OP_REVOKE`], [`CAP_OP_XREVOKE`].
pub const SYS_CAP: u64 = 10;
/// `SYS_OPEN(name_ptr, name_len, mode) -> File handle / -errno`. `mode` is the [`O_RW`] /
/// [`O_CREAT`] / [`O_PUBLIC`] bit set. The minted handle carries `CAP_READ` (plus `CAP_WRITE` when
/// opened RW).
pub const SYS_OPEN: u64 = 11;
/// `SYS_READ(handle, buf, len) -> count (0 = EOF) / -errno`. Needs `File` + [`CAP_READ`].
pub const SYS_READ: u64 = 12;
/// `SYS_XFER(dest_child_handle, src_handle, req_rights) -> transfer id / -errno` — deposit an
/// ATTENUATED copy of a capability into the recipient's inbox. The recipient is named owner-scoped,
/// by a `Child` handle the SENDER holds: there is no global process namespace.
pub const SYS_XFER: u64 = 13;
/// `SYS_RECV() -> handle / -errno` — pull a pending capability out of the CALLER's own inbox into
/// the CALLER's own handle row, so every row keeps its single writer.
pub const SYS_RECV: u64 = 14;
/// `SYS_SEEK(handle, offset) -> new offset / -errno`. Absolute. Seeking TO the size (the EOF
/// position) is legal; past it is `-EINVAL`.
pub const SYS_SEEK: u64 = 15;
/// `SYS_UNLINK(handle) -> 0 / -errno` — delete the file an open `File` + [`CAP_WRITE`] handle names.
/// Gated by the same single write CHECK, because a delete is a mutation.
pub const SYS_UNLINK: u64 = 16;
/// `SYS_CLOSE(handle) -> 0 / -errno`. Needs NO right — you may always close a handle you hold.
/// A double-close returns cleanly (`-EBADF`); a use-after-close is denied.
pub const SYS_CLOSE: u64 = 17;
/// `SYS_FGRANT(file_handle, child_handle, rights) -> 0 / -errno` — the owner of a private file
/// grants (a [`CAP_READ`]|[`CAP_WRITE`] subset) or revokes (`rights == 0`) access to the principal a
/// `Child` handle names. An ACL edge on the FILE; nothing is delivered to the grantee's table.
pub const SYS_FGRANT: u64 = 18;
/// `SYS_MSEND(frame_ptr, frame_len) -> 0 / -errno` — submit ONE v1 bus REQUEST frame (see the
/// `BUS_*` block). The kernel validates it fail-closed and STAMPS the sender's principal itself; a
/// caller-supplied principal is `-EINVAL`, never overwritten. aarch64 only today.
pub const SYS_MSEND: u64 = 19;
/// `SYS_MRECV(buf_ptr, buf_len) -> reply length / -errno` — dequeue the next reply, blocking while
/// the caller's mailbox is empty. aarch64 only today.
pub const SYS_MRECV: u64 = 20;
/// `SYS_THREAD_SPAWN(entry, sp, arg, place) -> thread handle / -errno` — a new ring-3 task in the
/// CALLER's OWN address space (same page tables), entered at `entry` on stack `sp` with `arg` in the
/// first-argument register. `place`: 0 = the caller's core, 1 = a sibling online core.
pub const SYS_THREAD_SPAWN: u64 = 21;
/// `SYS_THREAD_EXIT()` — never returns. Posts this thread's completion (waking a joiner) and drops
/// its hold on the shared address space; teardown happens only on the LAST thread.
pub const SYS_THREAD_EXIT: u64 = 22;
/// `SYS_THREAD_JOIN(handle) -> 0 / -ESRCH` — block until that thread finishes, then reap it.
pub const SYS_THREAD_JOIN: u64 = 23;
/// `SYS_FB_MAP() -> surface VA / -errno` — the SINGLE-surface compat path, superseded by
/// [`SYS_WIN_CREATE`]. aarch64 only. Ring 3 never receives the real scan-out either way.
pub const SYS_FB_MAP: u64 = 24;
/// `SYS_FB_PRESENT() -> 0 / -errno` — composite the compat surface. aarch64 only.
pub const SYS_FB_PRESENT: u64 = 25;
/// `SYS_FUTEX(uaddr, op, val) -> op-specific / -errno` — the wait/wake a ring-3 mutex or frame
/// barrier is built out of. `op` is [`FUTEX_WAIT`] or [`FUTEX_WAKE`]; `uaddr` is validated to lie in
/// the caller's writable window.
pub const SYS_FUTEX: u64 = 26;
/// `SYS_INPUT_POLL() -> packed event / -EAGAIN` — NON-BLOCKING drain of the calling process's own
/// input ring. The event layout is the `INPUT_EV_*` block; bit 63 is always clear.
pub const SYS_INPUT_POLL: u64 = 27;
/// `SYS_INPUT_WAIT() -> 0 / -EINVAL` — the BLOCKING half. Blocks until the ring MAY be non-empty and
/// dequeues NOTHING, so the caller's ordinary [`SYS_INPUT_POLL`] drain still sees every event and the
/// two compose without a "wait consumed my event" hazard.
pub const SYS_INPUT_WAIT: u64 = 28;
/// `SYS_WIN_CREATE(w, h) -> win id / -errno` — allocate a compositor window owned by the caller and
/// map its ARGB8888 surface (`stride = w * 4`) into the caller's window. The surface VA is published
/// in the read-only info page.
pub const SYS_WIN_CREATE: u64 = 29;
/// `SYS_WIN_PRESENT(win) -> status / -errno` — damage-mark + composite the WHOLE window. Fail-closed
/// on a free id (`-EBADF`) or another owner's window (`-EACCES`). The non-error statuses (bit 63
/// clear, so every `rc >> 63` failure test keeps working unchanged): `0` = the surface reached the
/// compositor — composited, headless, or coalesced into the panel frame in flight, three cases ring 3
/// deliberately CANNOT distinguish; `1` = declined, every window the caller owns is hidden
/// (PRESSURE-1 — a good citizen stops rendering).
///
/// CRYSTAL-HD, on the status that is deliberately NOT here. The held CRYSTAL-PACE half added a third
/// non-error status (`WIN_PRESENT_COALESCED = 2`) so a renderer could lock its render loop to the x86
/// compositor's frame edge. It is dropped, for two reasons that stand independently:
///
/// * Peter's ruling of 2026-08-13 (`9d12e7e0`, `docs/dev/OS/08_VIDEO/PARITY.md` §5.1) — a vug renders
///   UNPACED on every chip, "more drawing complexity, never artificial pacing". A status whose only
///   consumer is a self-pacing render loop is that pacer with the sleep moved one syscall outward.
/// * `0` for every success keeps this verb's contract IDENTICAL on both arches. aarch64 has no
///   coalescing pacer and could never answer a third status, so a ring-3 program written against a
///   3-valued x86 contract would silently mean something else on the Pi — exactly the divergence the
///   present-rows port was careful not to open.
pub const SYS_WIN_PRESENT: u64 = 30;
/// `SYS_WIN_MOVE(win, x, y) -> 0 / -errno`. aarch64 only today.
pub const SYS_WIN_MOVE: u64 = 31;
/// `SYS_WIN_CLOSE(win) -> 0 / -errno`. aarch64 only today; on both arches slot teardown closes every
/// window the address space still owns.
pub const SYS_WIN_CLOSE: u64 = 32;
/// `SYS_WIN_PRESENT_ROWS(win, y0, y1) -> 0 / -errno` — the DAMAGE-CARRYING present: declare which
/// SOURCE rows changed so the compositor repaints only those.
///
/// ADDITIVE by necessity, not by taste. Widening 30 in place is not safe: three of the four ring-3
/// stub sets declare the extra argument registers as clobbers they never write, so junk that landed
/// in range would silently UNDER-repaint an existing caller of 30. A new number cannot be reached by
/// an old binary at all. x86 only today, which is why `user-vug`'s `present_rows` carries a
/// MANDATORY whole-box fallback rather than treating the `-ENOSYS` as an error.
pub const SYS_WIN_PRESENT_ROWS: u64 = 33;

// --- 40..=48: the x86 socket family. -------------------------------------------------------------
//
// It lives at 40..=48 and NOT at the 19..=27 it originally claimed. The shared-number law is that a
// number means the same verb on every arch, and aarch64 had already spent 19..=27 on MSEND/MRECV,
// the thread verbs, FB_MAP/FB_PRESENT, FUTEX and INPUT_POLL. Nothing caught the collision because
// the two families never had to coexist — until x86 grew the window and thread verbs, at which point
// `SYS_INPUT_POLL` and `SYS_ACCEPT` would both have had to be 27 in the SAME dispatch. Moving the
// x86-only family (the arch alone in using these ids) to a free contiguous block restored the law.
// Relative order is preserved so the family still reads the same.

/// `SYS_SOCKET(domain, ty) -> handle / -errno`. `ty`: 0 = datagram (UDP), 1 = stream (TCP). The
/// handle is a capability exactly like a `File`, minted with [`CAP_READ`]|[`CAP_WRITE`], so
/// [`SYS_CAP`] GRANT can attenuate a socket to send-only or recv-only.
pub const SYS_SOCKET: u64 = 40;
/// `SYS_BIND(handle, port) -> 0 / -errno` — name a local UDP port. Needs [`CAP_WRITE`] (a
/// configuring authority).
pub const SYS_BIND: u64 = 41;
/// `SYS_SENDTO(handle, msg_ptr, msg_len) -> count / -errno`. `msg` is [`SOCKADDR_HDR_LEN`] bytes of
/// destination header followed by the payload. Needs [`CAP_WRITE`].
pub const SYS_SENDTO: u64 = 42;
/// `SYS_RECVFROM(handle, buf, len) -> total / -EAGAIN` — writes the same header shape (SOURCE
/// address) followed by the payload. NON-BLOCKING: the IF-masked handler cannot block. Needs
/// [`CAP_READ`].
pub const SYS_RECVFROM: u64 = 43;
/// `SYS_CONNECT(handle, msg_ptr, msg_len) -> 0 / -EINPROGRESS / -ECONNREFUSED` — active-open to the
/// peer in `msg`'s [`SOCKADDR_HDR_LEN`]-byte header. NON-BLOCKING; ring 3 polls by re-calling.
pub const SYS_CONNECT: u64 = 44;
/// `SYS_SEND(handle, buf, len) -> count queued / -EAGAIN / -ENOTCONN`. Needs [`CAP_WRITE`].
pub const SYS_SEND: u64 = 45;
/// `SYS_SOCK_RECV(handle, buf, len) -> count / -EAGAIN / 0 at clean end-of-stream`. Named
/// `SOCK_RECV`, not `RECV`, because 14 is the capability-transfer inbox recv. Needs [`CAP_READ`].
pub const SYS_SOCK_RECV: u64 = 46;
/// `SYS_LISTEN(handle, backlog) -> 0 / -errno` — arm a passive listener.
pub const SYS_LISTEN: u64 = 47;
/// `SYS_ACCEPT(handle) -> new handle / -EAGAIN` — poll for an inbound connection and mint a fresh
/// socket capability for it.
pub const SYS_ACCEPT: u64 = 48;

/// `SYS_CPUPULSE(ptr) -> 0 / -EFAULT` — copy the per-core load SAMPLE ([`UserPulse`]'s layout) out
/// to ring 3.
///
/// It hands out RAW CUMULATIVE counters, never percentages, and that is the point: "load" is only
/// defined relative to a refresh window the kernel does not know, and a caller handed a pre-cooked
/// percent could not tell an honest 0% from a FROZEN counter — the one distinction the display rule
/// exists to preserve. `(busy, idle)` per core plus the observer's own core index gives ring 3 every
/// input that rule needs and no fabricated ones.
///
/// x86 dispatches it; aarch64 does not (D2) — reserved there, answers `-ENOSYS`.
pub const SYS_CPUPULSE: u64 = 49;

/// `SYS_RENAME(src_ptr, src_len, dst_ptr, dst_len) -> 0 / -errno` (STOR-1 M2) — re-bind a
/// runtime-created file from one name to another.
///
/// NAME to NAME, not handle to name, and the argument shape is MATCHED FROM THE Pi rather than
/// invented. aarch64 has no rename syscall at all, so its ONLY rename ABI is the v1 bus verb `mv`,
/// whose frozen body is `[src_len][src][dst]` — two names in that order, owner-only, create-new-only
/// on the destination. Taking the same two names in the same order with the same errno table is what
/// lets a program be written ONCE: `mv A B` spoken over the bus and `SYS_RENAME(A, B)` spoken
/// directly are then the SAME QUESTION, which is exactly the property the bus equivalence witness
/// exists to assert. A handle-based rename could not have been that — and on x86 it could barely
/// have worked, because after STOR-1 M1 a created file commonly has NO open descriptor and so no
/// handle to name it by.
///
/// The fourth argument rides `r10` from ring 3 on x86 (`SYSCALL` destroys `rcx`), as [`SYS_THREAD_SPAWN`]'s
/// fourth does, and the entry stub moves it to the 5th C register; on aarch64 it is `x3`, like every SVC's.
///
/// Errnos SHARED by both arches for the same cause: `-EINVAL` (empty or oversized name, checked before any
/// byte is read) · `-EFAULT` (a bad name pointer) · `-ENOENT` (no such source, a non-UTF-8 name, or a name
/// with a directory component — both rename in the root) · `-EACCES` (not the owner: DELETE authority, since
/// a content grantee able to re-point a name could steal it; x86 also the shared window and a staged name,
/// aarch64 the ACL store) · `-EEXIST` (the destination exists). Arch storage conditions: x86 `-EBUSY` (the
/// destination's deferred delete is pending, or a RELEASE of the source is mid-way on another core — a
/// transient) and `-EIO`; aarch64 `-EISDIR` `-ENODEV` `-EAGAIN` `-EIO`. NEITHER arch refuses an OPEN source
/// (STOR-2, rmbp-ledger B185): the descriptor follows the FILE, and the old name is `-ENOENT` while it lives.
///
/// Dispatched on BOTH arches since STOR-2: aarch64's arm is `bus_mv`'s body under the caller's own identity,
/// x86's is the body `busx_mv` calls, so `mv A B` and `SYS_RENAME(A, B)` are one function on each arch.
pub const SYS_RENAME: u64 = 50;

// =================================================================================================
// Sub-ops and flags — the encodings ring 3 passes IN
// =================================================================================================

/// [`SYS_FUTEX`] `op`: block iff `*uaddr == val`.
pub const FUTEX_WAIT: u64 = 0;
/// [`SYS_FUTEX`] `op`: wake up to `val` waiters on that key; returns the count woken.
pub const FUTEX_WAKE: u64 = 1;

/// [`SYS_CAP`] op: `a1` = source handle, `a2` = requested rights -> a new ATTENUATED handle to the
/// same target. Requires [`CAP_GRANT`] on the source.
pub const CAP_OP_GRANT: u64 = 0;
/// [`SYS_CAP`] op: `a1` = handle to drop -> 0. Clears a handle the caller owns.
pub const CAP_OP_REVOKE: u64 = 1;
/// [`SYS_CAP`] op: `a1` = a transfer id [`SYS_XFER`] returned. Sender-only and single-level —
/// revoking makes the RECEIVED capability stale at its next resolve (and discards it if still
/// pending in the inbox), but does NOT cascade through further re-transfers.
pub const CAP_OP_XREVOKE: u64 = 2;

/// Capability rights mask. Gates [`SYS_READ`] and socket recv.
pub const CAP_READ: u32 = 1 << 0;
/// Gates [`SYS_WRITE`] to a `File`, [`SYS_UNLINK`], socket send, and socket configuration.
pub const CAP_WRITE: u32 = 1 << 1;
/// Reserved: execute.
pub const CAP_EXEC: u32 = 1 << 2;
/// Required on the SOURCE handle of a [`CAP_OP_GRANT`].
pub const CAP_GRANT: u32 = 1 << 3;
/// Revoking a handle that carries this kills its whole derivation SUBTREE.
pub const CAP_REVOKE: u32 = 1 << 4;

/// [`SYS_OPEN`] `mode` bit 0: open read-WRITE. Bit 0 clear is read-only.
pub const O_RW: u64 = 1 << 0;
/// [`SYS_OPEN`] `mode` bit 1: create the file if absent. A create is inherently RW, so the fixtures
/// pass `O_CREAT | O_RW` = 3. `O_TRUNC`/`O_EXCL`/`O_APPEND` stay reserved.
pub const O_CREAT: u64 = 1 << 1;
/// [`SYS_OPEN`] `mode` bit 2: opt an `O_CREAT` of a NEW name OUT of owned-by-default into
/// world-access. Ignored on an open of an existing file (ownership is fixed at create) and outside
/// `O_CREAT`. A private create records the creator as OWNER; this keeps the pre-U6 open-by-anyone
/// behaviour.
pub const O_PUBLIC: u64 = 1 << 2;

// =================================================================================================
// Packed layouts — what ring 3 reads BACK
// =================================================================================================

/// [`SYS_INPUT_POLL`]'s packed event: the type field's shift. `[55:48]` is the type, the payload is
/// the low 32 bits, and bit 63 is always clear so an event can never be mistaken for `-errno`.
pub const INPUT_EV_TYPE_SHIFT: u32 = 48;
/// Mask for the type field once shifted down.
pub const INPUT_EV_TYPE_MASK: u64 = 0xFF;

/// A key PRESS. Payload `[7:0]` = ASCII, or one of the `KEY_*` C0 arrow codes, or a [`KEY_CTRL_DIGIT`] / [`KEY_CTRL_TAB`] /
/// [`KEY_CTRL_ENTER`] chord byte or [`KEY_PGUP`] / [`KEY_PGDN`] (`0x80..=0x90`: the payload carries no modifier field, so a modified key the ring must tell apart presses as
/// a byte of its own).
pub const INPUT_EV_KEY_DOWN: u64 = 1;
/// A key RELEASE. Same payload as the press.
pub const INPUT_EV_KEY_UP: u64 = 2;
/// Relative pointer motion. Payload `[31:16]` = dx, `[15:0]` = dy, both `i16`.
pub const INPUT_EV_MOUSE_REL: u64 = 3;
/// Absolute pointer position. Payload `[31:16]` = x, `[15:0]` = y, both `i16` ([`input_ev_xy`] decodes,
/// [`input_ev_xy_payload`] encodes).
///
/// AETHERPTR (rmbp-ledger B543) — THE CONTRACT: x and y are the SYSTEM pointer's position in the receiving
/// program's WINDOW pixels — the panel position minus the content origin of that program's frontmost window,
/// divided by the window's integer upscale (`wm::WindowInfo::{x, y, scale}`), so `(0, 0)` is the surface's
/// top-left pixel and the unit is the surface pixel the program draws. The value is NOT clamped: a pointer
/// outside the window reads negative or past `w`/`h`, which is how a drag held past an edge is seen. A
/// program that owns no window is handed panel pixels (origin 0, scale 1). The system sprite is the ONE
/// pointer on the glass: a program hit-tests from this position and never draws or estimates its own.
/// x86 delivers one after every RELATIVE report it hands the focused program (the `INPUT_EV_MOUSE_REL`
/// first, then this) and for every absolute (tablet) report in place of the device's raw 0..=32767
/// coordinate. aarch64 does the same on an image with the window system (`desktop_firmware`, AETHERPTR2
/// rmbp-ledger B547); an aarch64 image without it has no window to map into and forwards the device coordinate
/// unchanged (`arch/aarch64/syscall.rs`, the `Event::MouseAbsolute` arm's knob-off half). On both arches one is
/// also written at focus ARRIVAL (`user_input_set_active`, right after the ring reset, for an owner with a
/// window), so a press that moves focus is hit-tested at the pointer's position, not at the last point the
/// program was handed while it last had focus.
pub const INPUT_EV_MOUSE_ABS: u64 = 4;
/// A pointer button state. Payload `[7:0]` = button bitmask.
pub const INPUT_EV_BUTTON: u64 = 5;
/// WHEEL: one scroll-wheel report. Payload `[7:0]` = the HID boot-mouse wheel byte, a SIGNED `i8` in
/// the usual HID sense — POSITIVE is scroll-up / away from the user, negative is scroll-down. Ring 3
/// must sign-extend: `input_ev_payload(ev) as u8 as i8`. Only ever emitted for a NONZERO delta, so a
/// consumer never sees a no-op detent; and only from a report that ACTUALLY carried a wheel byte — a
/// 3-byte relative boot report (a mouse with no wheel) emits nothing rather than a fabricated zero.
pub const INPUT_EV_WHEEL: u64 = 6;
/// APPCLIP (R61): a RESOLVED DESKTOP ACTION — the `⌘C`/`⌘V`/`⌘X`/`⌘A` family, judged by the theme's
/// binding table at the HID decoder and delivered to the focused program exactly the way a key is.
/// Payload `[7:0]` = the action's DISCRIMINANT, which is never `0`:
/// `1` screenshot, `2` screenshot-region, `3` copy, `4` cut, `5` paste, `6` select-all, `7` log-out,
/// and TERMSEL's selection actions `8` select-left, `9` select-right, `10` select-line-start,
/// `11` select-line-end, `12` deselect (appended, 2026-09-23), and TERMSEL2's caret actions `13`
/// cursor-left, `14` cursor-right, `15` cursor-line-start, `16` cursor-line-end (appended, 2026-09-23); … `49` interrupt; `50` start (WINKEY B665, appended 2026-10-19: the Windows key alone — reserved for ring-3 delivery, not emitted by the kernel yet).
/// The kernel side of that mapping is `video::clipboard::action_code` — ONE definition, read by both
/// arches' `pack_input`. Adding an action appends a value; changing one is an ABI break.
///
/// A program that does not implement the clipboard ignores this exactly as it ignores
/// [`INPUT_EV_WHEEL`]: the type is unknown to it and its dispatch falls through. `Ctrl-C` never
/// arrives as one of these — the table does not claim it, so it is still an ordinary
/// [`INPUT_EV_KEY_DOWN`] carrying `0x03`, which is R61's point.
///
/// Numbered 7, the next free code, and NOT inserted beside [`INPUT_EV_KEY_UP`] where it belongs by
/// kind: these values are on the wire, so the block reads in kind order only until the first
/// addition, and what the ABI fixes is the number, not its position in this file.
pub const INPUT_EV_ACTION: u64 = 7;

/// Pack an event the way both kernels do. One definition, so the encode and the decode below cannot
/// drift apart.
#[inline]
pub const fn input_ev_pack(ty: u64, payload: u64) -> u64 {
    (ty << INPUT_EV_TYPE_SHIFT) | payload
}
/// The type field of a packed event.
#[inline]
pub const fn input_ev_type(ev: u64) -> u64 {
    (ev >> INPUT_EV_TYPE_SHIFT) & INPUT_EV_TYPE_MASK
}
/// The payload field of a packed event.
#[inline]
pub const fn input_ev_payload(ev: u64) -> u64 {
    ev & 0xFFFF_FFFF
}
/// AETHERPTR (B543): the signed `(x, y)` pair of an [`INPUT_EV_MOUSE_ABS`] or [`INPUT_EV_MOUSE_REL`]
/// payload — `[31:16]` and `[15:0]`, each sign-extended from `i16`.
#[inline]
pub const fn input_ev_xy(payload: u64) -> (i32, i32) {
    ((payload >> 16) as u16 as i16 as i32, payload as u16 as i16 as i32)
}
/// AETHERPTR (B543): the payload for the pair `(x, y)`, each narrowed to `i16` — the encode
/// [`input_ev_xy`] inverts. The x86 producer and the kernel's `tests aether` drive pack through this.
#[inline]
pub const fn input_ev_xy_payload(x: i32, y: i32) -> u64 {
    ((x as i16 as u16 as u64) << 16) | (y as i16 as u16 as u64)
}

/// Arrow keys ride the otherwise-unused C0 range `0x1C..=0x1F` (the four ASCII "information
/// separator" codes), so one byte of payload carries printable keys and arrows alike with no escape
/// sequences and no second field. Shift does not change an arrow.
pub const KEY_RIGHT: u8 = 0x1C;
/// See [`KEY_RIGHT`].
pub const KEY_LEFT: u8 = 0x1D;
/// See [`KEY_RIGHT`].
pub const KEY_DOWN: u8 = 0x1E;
/// See [`KEY_RIGHT`].
pub const KEY_UP: u8 = 0x1F;
/// ESC — plain ASCII, listed here because it sits one below the arrow block and every consumer of
/// the arrows wants it too.
pub const KEY_ESC: u8 = 0x1B;
/// Ctrl + a main-row digit PRESSES as `KEY_CTRL_DIGIT | d` — Ctrl+1 = `0x81` … Ctrl+9 = `0x89`, Ctrl+0 = `0x80`
/// (SMALLFIX9, rmbp-ledger B533: the shared HID fold `hid_key_ascii`, whose `HID_KEY_CTRL_DIGIT` is this value). The
/// range is one no key and no other fold produces, and every ASCII consumer takes `0x20..=0x7E` only, so a program
/// that does not read it ignores it. The RELEASE is the bare digit (`KEY_UP '1'`): a release cannot know the press's
/// modifiers, so a reader marks the digit's release owed at the press (UNAKEYS B552: UNA.ELF's pane switch). The
/// keypad digits and Alt/Cmd + digit stay suppressed.
pub const KEY_CTRL_DIGIT: u8 = 0x80;
/// Ctrl+Tab PRESSES as `0x8A`, Ctrl+Shift+Tab as `0x8B`, Ctrl+`=` (Shift or not: Ctrl+plus) as `0x8C`, Ctrl+`-` as
/// `0x8D` (AETHERMETAL5, LEDGER SR109: the same shared HID fold, `HID_KEY_CTRL_TAB` .. `HID_KEY_CTRL_MINUS`), the bytes
/// after the [`KEY_CTRL_DIGIT`] chords and on the same terms: no key and no other fold produces them, an ASCII
/// consumer ignores them, and the RELEASE is the bare key (`KEY_UP` Tab / `=` / `-`). Aether's chrome binds them to
/// the next / previous tab and zoom in / out. The keypad `+`/`-` and Alt/Cmd chords stay suppressed.
pub const KEY_CTRL_TAB: u8 = 0x8A;
/// See [`KEY_CTRL_TAB`].
pub const KEY_CTRL_SHIFT_TAB: u8 = 0x8B;
/// See [`KEY_CTRL_TAB`].
pub const KEY_CTRL_PLUS: u8 = 0x8C;
/// See [`KEY_CTRL_TAB`].
pub const KEY_CTRL_MINUS: u8 = 0x8D;
/// Ctrl+Enter PRESSES as `0x8E` (SHELLABI, rmbp-ledger B612: the same shared HID fold, `HID_KEY_CTRL_ENTER`), the
/// next byte after [`KEY_CTRL_MINUS`] and on the same terms: no key and no other fold produces it, an ASCII consumer
/// ignores it, the RELEASE is the bare Enter (`KEY_UP '\n'`). The main-row Return only (usage 0x28); the keypad
/// Enter and Alt/Cmd+Enter stay suppressed. Lumen sends on it.
pub const KEY_CTRL_ENTER: u8 = 0x8E;
/// A bare PageUp PRESSES (and releases) as `0x8F`, PageDown as `0x90` (SHELLABI B612: the HID table's rows 0x4B / 0x4E,
/// which held no byte). They are NOT C0 codes like the arrows: every C0 byte is already taken (the arrows 0x1C..=0x1F,
/// Esc, BS/Tab/LF/CR, and Ctrl+letter's folds 0x01..=0x1A), so they take the next bytes of the chord range, whose
/// terms they share (no other key produces them; an ASCII consumer ignores them). Shift does not change them — as
/// with the arrows, Shift+PgUp/PgDn ALSO delivers the keymap's ScrollPageUp/Down action, so a program binds one of
/// the two, never both. Ctrl/Alt/Cmd+PgUp/PgDn stay suppressed.
pub const KEY_PGUP: u8 = 0x8F;
/// See [`KEY_PGUP`].
pub const KEY_PGDN: u8 = 0x90;
const _: () = assert!(KEY_CTRL_ENTER == KEY_CTRL_MINUS + 1 && KEY_PGUP == KEY_CTRL_ENTER + 1 && KEY_PGDN == KEY_PGUP + 1);

/// [`SYS_GETINFO`]'s payload: `#[repr(C)]`, no padding, so the byte view is exactly the two fields
/// in declaration order — `pid` at 0, `ticks` at 8.
///
/// `pid` is the scheduler task id. For `ticks`, read [`GETINFO_TICK_HZ`]: **its unit is per-arch**.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UserInfo {
    /// The calling task's scheduler id.
    pub pid: u64,
    /// Monotonic since boot, in units of [`GETINFO_TICK_HZ`] per second.
    pub ticks: u64,
}

/// The rate of [`UserInfo::ticks`], in Hz. **THE D1 CONSTANT** — this is the whole reason the
/// divergence ledger exists, so it is worth the paragraph.
///
/// The two kernels fill that field from two different clocks, and both are shipped, metal-proven
/// behaviour that this crate does not get to change:
///
///   * x86_64 — `arch::ticks()`, from the local-APIC heartbeat ARMED at `apic::TICK_HZ` = 1000 Hz.
///     One tick is one millisecond. Strictly: one tick is one millisecond once `apic::calibrate` has
///     set the divisor; before that the heartbeat runs on the fixed fallback count (~0.8 ms/tick
///     under QEMU, unmeasured on metal), so the earliest ticks of a boot are approximate. Every
///     consumer of this timebase already lives with that — `arch::ms_to_ticks`, and therefore
///     `sched::sleep_ms`, derive from the same armed rate — and it is orders of magnitude smaller
///     than the 4x this constant exists to prevent.
///   * aarch64 — `timer::ticks()`, the 250 Hz scheduler tick. One tick is four milliseconds; the
///     down-counter reload is `CNTFRQ / TICK_HZ`, so there is no calibration phase to qualify.
///
/// Both kernels bind this constant to their own timer with a `const _: () = assert!` beside
/// `sys_getinfo` (`== apic::TICK_HZ` on x86, `== super::timer::TICK_HZ` on aarch64), so this is not a
/// fourth hand-copy of the number: retuning either heartbeat without moving this constant is a
/// COMPILE ERROR, not a silently wrong fps readout.
///
/// Ring 3 must therefore NEVER hard-code a rate, and must never assume the field is milliseconds.
/// Ask this constant, or convert with [`getinfo_ticks_to_ms`]. Both mistakes were live in the tree:
/// `user-vug` assumed 250 Hz everywhere (fps 4x low on x86) and `user-pulse` assumed milliseconds
/// everywhere (a 3 s animation taking 12 s on the Pi).
///
/// The fallback arm exists only so the crate compiles when someone type-checks it for the host; no
/// UnaOS kernel runs on a third arch.
#[cfg(target_arch = "x86_64")]
pub const GETINFO_TICK_HZ: u64 = 1000;
/// See the `x86_64` arm.
#[cfg(target_arch = "aarch64")]
pub const GETINFO_TICK_HZ: u64 = 250;
/// See the `x86_64` arm.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub const GETINFO_TICK_HZ: u64 = 1000;

/// Convert a [`UserInfo::ticks`] reading (or a difference of two) to milliseconds on whichever arch
/// this is compiled for.
#[inline]
pub const fn getinfo_ticks_to_ms(ticks: u64) -> u64 {
    ticks * 1000 / GETINFO_TICK_HZ
}

/// The ABI cap on cores [`SYS_CPUPULSE`] reports. FIXED, because it sizes a `#[repr(C)]` struct a
/// ring-3 program declares from this document — it is ABI, not an implementation detail, and it is
/// deliberately NOT derived from `vug::MAX_METER_CPUS` (the in-kernel meter's scratch cap, which is
/// free to change without breaking a shipped ring-3 binary). They happen to be equal today at 16.
pub const PULSE_MAX_CPUS: usize = 16;

/// The [`SYS_CPUPULSE`] payload as a count of `u64` words: `ncpu`, `demo`, then
/// [`PULSE_MAX_CPUS`] `(busy, idle)` pairs.
pub const PULSE_WORDS: usize = 2 + PULSE_MAX_CPUS * 2;

/// [`SYS_CPUPULSE`]'s payload. `#[repr(C)]` plain-old-data, no padding (all `u64`), so the byte
/// layout is stable for the ring-3 program reading it back: `ncpu` at 0, `demo` at 8, then
/// `PULSE_MAX_CPUS` pairs of cumulative `(busy, idle)` tick counts, core-major — core `c`'s busy
/// count at `16 + c*16`, its idle count at `24 + c*16`. 272 bytes total. Entries at or past `ncpu`
/// are ZEROED, never stale, so a caller that trusts `ncpu` and one that scans the whole array agree.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct UserPulse {
    /// Cores the meter covers, `<= PULSE_MAX_CPUS`.
    pub ncpu: u64,
    /// The core the CALLER is executing on.
    pub demo: u64,
    /// `(busy, idle)` pairs, core-major.
    pub ticks: [u64; PULSE_MAX_CPUS * 2],
}

/// The 8-byte address header the UDP/TCP socket verbs put in front of a payload:
/// `[ip[4]][port u16 LE][pad u16]`.
pub const SOCKADDR_HDR_LEN: usize = 8;

// =================================================================================================
// The BUS v1 wire (D3) — the on-UnaOS SMessage transport carried by SYS_MSEND / SYS_MRECV
// =================================================================================================

/// Frame magic: `b"UBS1"` — UnaOS Bus, wire v1.
pub const BUS_MAGIC: [u8; 4] = *b"UBS1";
/// Wire version. A bump is a protocol break — rule on it; never bump it silently.
pub const BUS_VERSION: u8 = 1;
/// Header length. Layout (little-endian):
///   `0..4` magic, `4..5` version, `5..6` kind, `6..7` verb, `7..8` reserved(=0),
///   `8..12` corr(u32), `12..16` status(i32), `16..48` principal(32 B), `48..52` body_len(u32).
///
/// REQUEST: `status` MUST be 0 and `principal` MUST be all-zero — the kernel stamps the sender's
/// record itself, after validation, and a caller-supplied one is rejected rather than overwritten.
/// REPLY: `verb` and `corr` echo the request; `status` is 0 with a typed body, or a negative errno
/// with an EMPTY body.
pub const BUS_HDR_LEN: usize = 52;
/// HARD decode ceiling for the body — the max forced allocation per frame.
pub const BUS_BODY_MAX: usize = 4096;
/// The whole-frame ceiling: header + max body.
pub const BUS_FRAME_MAX: usize = BUS_HDR_LEN + BUS_BODY_MAX;

/// Frame kind: a request from ring 3.
pub const BUS_KIND_REQUEST: u8 = 1;
/// Frame kind: the kernel's reply. A reply echoes its request's verb.
pub const BUS_KIND_REPLY: u8 = 2;

/// Read-side verb: list the root directory.
pub const BUS_VERB_LS: u8 = 1;
/// Read-side verb: read a root file.
pub const BUS_VERB_CAT: u8 = 2;
/// Read-side verb: copy a root file.
pub const BUS_VERB_CP: u8 = 3;
/// Write-side verb: create-or-truncate a root file with a typed content payload.
pub const BUS_VERB_WRITE: u8 = 4;
/// Write-side verb: unlink a root file by name — owner-only, durable ACL clear first.
pub const BUS_VERB_RM: u8 = 5;
/// Write-side verb: rename a root file in place — owner-only, ACL name re-bind.
pub const BUS_VERB_MV: u8 = 6;
/// NOTICE: raise a notice on the glass — body = up to two lines of text (`\n`-separated, printable ASCII), the
/// TITLE is the caller's own program name (kernel-stamped owner, never caller-supplied). Fire-and-forget:
/// the reply is an empty status-0 frame. 7/8/9 are APPMENU's MENU_PUBLISH/CLEAR/GET; 10 is the next free tag.
pub const BUS_VERB_NOTICE: u8 = 10;

/// 8.3 name bound — mirrors the `SYS_OPEN` name bound the equivalence witness holds `cat`/`cp` to.
pub const BUS_NAME_MAX: usize = 12;

// =================================================================================================
// Shared sentinel values (D4)
// =================================================================================================
//
// These are magic numbers a ring-3 program writes and the kernel matches. They are ABI in the only
// sense that matters: change one side alone and a witness silently stops firing.

/// The `SYS_EXIT` status both K2 enforcement blobs use, so their exits are accounted separately.
pub const EXIT_STATUS_K2: u64 = 0x82;
/// The `SYS_EXIT` status `midden` uses.
pub const EXIT_STATUS_MIDDEN: u64 = 0xB5;
/// The token `ELFHELLO.ELF` hands the kernel through [`SYS_REPORT`].
pub const ELF1_WITNESS_TOKEN: u64 = 0x1E;

// =================================================================================================
// Errno — the negative returns ring 3 must recognise
// =================================================================================================
//
// Linux values, as `i64`, ready to compare a raw syscall return against.

/// No such process / thread handle.
pub const ESRCH: i64 = -3;
/// The handle is no console.
pub const ENOTTY: i64 = -25;
/// No such file or directory.
pub const ENOENT: i64 = -2;
/// Bad file descriptor / handle.
pub const EBADF: i64 = -9;
/// No such child.
pub const ECHILD: i64 = -10;
/// Would block — the honest answer from every non-blocking verb, never an error.
pub const EAGAIN: i64 = -11;
/// Permission denied — the capability and ACL refusal.
pub const EACCES: i64 = -13;
/// Bad address: the pointer failed the copy seam's validation.
pub const EFAULT: i64 = -14;
/// Invalid argument.
pub const EINVAL: i64 = -22;
/// Not connected.
pub const ENOTCONN: i64 = -107;
/// Operation now in progress — a TCP connect still handshaking.
pub const EINPROGRESS: i64 = -115;
/// Connection refused.
pub const ECONNREFUSED: i64 = -111;
/// The dispatcher's default arm: this kernel does not implement that number. A ring-3 program that
/// calls a verb its arch reserves but does not dispatch gets exactly this.
pub const ENOSYS: i64 = -38;

// =================================================================================================
// Self-checks — the table's own invariants, enforced at compile time in every consumer.
// =================================================================================================

/// The shared block is contiguous and the socket family starts clear of it: a future verb minted at
/// 34..=39 cannot silently land on a socket number, and a socket number cannot land on a shared one.
const _: () = assert!(SYS_WIN_PRESENT_ROWS == 33 && SYS_SOCKET == 40);
/// `SYS_RENAME` is the high-water mark; the next verb minted takes 51. (STOR-1 M2 took 50, which is
/// the number this line said was next — the note is kept accurate rather than kept.)
const _: () = assert!(SYS_RENAME > SYS_CPUPULSE && SYS_CPUPULSE > SYS_ACCEPT);
/// The packed event must never collide with a negative return: type 5 shifted left 48 leaves bit 63
/// clear with room to spare.
const _: () = assert!(input_ev_pack(INPUT_EV_BUTTON, 0xFFFF_FFFF) < (1u64 << 63));
// AETHERPTR (B543): the window-px pair round-trips, negatives included (a pointer left of / above the window).
const _: () = assert!(input_ev_xy(input_ev_xy_payload(-7, 1439)).0 == -7 && input_ev_xy(input_ev_xy_payload(-7, 1439)).1 == 1439);
/// The pulse payload's word count and its struct must describe the same bytes.
const _: () = assert!(PULSE_WORDS * 8 == core::mem::size_of::<UserPulse>());
/// `UserInfo` is the two-word POD its copy-out seam assumes.
const _: () = assert!(core::mem::size_of::<UserInfo>() == 16);
/// `O_CREAT | O_RW` is the `3` every create fixture passes.
const _: () = assert!(O_CREAT | O_RW == 3);

// =================================================================================================
// APPMENU (R73, arc (a)) — the menu verb. An app publishes a menu TREE over the frozen bus; the kernel
// registry holds it keyed by the caller's kernel-stamped identity; a pick comes back to the owner as
// `INPUT_EV_MENU_PICK`. No new syscall: `SYS_MSEND`/`SYS_MRECV` are board-uniform since BUSX86. The
// design ledger is `video/menubar.rs` (THE MENU PROTOCOL); the two corrections it needed are applied
// here — the input tag is 8 (6 and 7 landed first), and the transport is no longer aarch64-only.
// Appended at the file tail so no existing line moves.
// =================================================================================================

/// Bus verb: publish this principal's menu tree (replaces its entry). Body = [`MenuWireHdr`] then
/// `count` [`MenuWireItem`]s, exactly `MENU_HDR_LEN + count * MENU_ITEM_LEN` bytes. Refused whole.
pub const BUS_VERB_MENU_PUBLISH: u8 = 7;
/// Bus verb: drop this principal's menu entry. Empty body.
pub const BUS_VERB_MENU_CLEAR: u8 = 8;
/// Bus verb: read a menu tree. Body = empty (the caller's own) or 8 bytes LE = the target owner id.
/// The reply body is the tree in the publish shape, or EMPTY when that owner has none.
pub const BUS_VERB_MENU_GET: u8 = 9;

/// A menu pick delivered to the TREE'S OWNER (never to the focused slot). Payload `[31:0]` = the
/// publisher's own item id. Bit 63 stays clear ([`input_ev_pack`]'s invariant).
pub const INPUT_EV_MENU_PICK: u64 = 8;
/// WINRESIZE (R75): the window system resized this process's window (a frame drag, or Ctrl+Shift+arrow).
/// Payload `[31:16]` = new content width, `[15:0]` = new content height, both SOURCE pixels (`u16`). The
/// surface slot and stride are unchanged: the program redraws `w` x `h` of it. Programs that do not
/// resize ignore the unknown type. Numbered 9, the next free code.
pub const INPUT_EV_WIN_RESIZE: u64 = 9;
/// APPMENU2 (B393): the window manager asks this process to QUIT (Cmd-Q, the app menu's Quit, the dock
/// tile's Quit). Payload `[31:0]` = the window id the request was taken on. The app may save and close its
/// windows itself and exit; the WM kills the process if it is still running 3 s later. Programs that do not
/// handle it are killed at the bound, exactly as before. Numbered 10, the next free code.
pub const INPUT_EV_CLOSE_REQ: u64 = 10;
/// APPMENU2 — the bound, in milliseconds, between a close request and the WM's kill.
pub const CLOSE_REQ_BOUND_MS: u64 = 3000;

/// The wire encoding's version. A bump is a protocol break: rule on it, never bump silently.
pub const MENU_WIRE_VERSION: u8 = 1;
/// Label bytes per item, ASCII, not NUL-terminated.
pub const MENU_LABEL_MAX: usize = 24;
/// Levels: a title and its rows. Deeper is refused.
pub const MENU_DEPTH_MAX: usize = 2;
/// Items per tree, total across depths.
pub const MENU_ITEMS_MAX: usize = 64;
/// Item flag: not pickable.
pub const MENU_FLAG_DISABLED: u32 = 1 << 0;
/// Item flag: a separator row.
pub const MENU_FLAG_SEPARATOR: u32 = 1 << 1;
/// Item flag: carries a check mark.
pub const MENU_FLAG_CHECKED: u32 = 1 << 2;
/// Item flag: a top-level TITLE whose children (items whose `parent` is this item's `id`) are its rows.
pub const MENU_FLAG_SUBMENU: u32 = 1 << 3;
/// The flag bits a publisher may set; any other bit refuses the tree.
pub const MENU_FLAGS_KNOWN: u32 = MENU_FLAG_DISABLED | MENU_FLAG_SEPARATOR | MENU_FLAG_CHECKED | MENU_FLAG_SUBMENU;

/// One item on the wire: fixed width, so the kernel walks records and parses nothing.
/// `parent == 0` is a top-level item, which MUST be a `MENU_FLAG_SUBMENU` title with a nonzero `id`.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MenuWireItem {
    pub id: u32,
    pub parent: u32,
    pub flags: u32,
    pub label_len: u8,
    pub label: [u8; MENU_LABEL_MAX],
    pub _pad: [u8; 3],
}
/// Bytes per wire item.
pub const MENU_ITEM_LEN: usize = 40;
/// The body header: `[version u8][count u8][0][0]`.
pub const MENU_HDR_LEN: usize = 4;

impl MenuWireItem {
    /// An all-zero item (an unused record).
    pub const ZERO: MenuWireItem = MenuWireItem { id: 0, parent: 0, flags: 0, label_len: 0, label: [0; MENU_LABEL_MAX], _pad: [0; 3] };
    /// Build an item from an ASCII label; a label over [`MENU_LABEL_MAX`] is truncated HERE (a ring-3
    /// helper's convenience) — the kernel never truncates, it refuses.
    pub const fn new(id: u32, parent: u32, flags: u32, label: &[u8]) -> MenuWireItem {
        let mut it = MenuWireItem::ZERO;
        it.id = id;
        it.parent = parent;
        it.flags = flags;
        let n = if label.len() < MENU_LABEL_MAX { label.len() } else { MENU_LABEL_MAX };
        let mut i = 0;
        while i < n {
            it.label[i] = label[i];
            i += 1;
        }
        it.label_len = n as u8;
        it
    }
    /// The 40 wire bytes, little-endian, padding zero.
    pub const fn to_bytes(&self) -> [u8; MENU_ITEM_LEN] {
        let mut b = [0u8; MENU_ITEM_LEN];
        let (i, p, f) = (self.id.to_le_bytes(), self.parent.to_le_bytes(), self.flags.to_le_bytes());
        let mut k = 0;
        while k < 4 {
            b[k] = i[k];
            b[4 + k] = p[k];
            b[8 + k] = f[k];
            k += 1;
        }
        b[12] = self.label_len;
        let mut j = 0;
        while j < MENU_LABEL_MAX {
            b[13 + j] = self.label[j];
            j += 1;
        }
        b
    }
    /// Decode one record from exactly [`MENU_ITEM_LEN`] bytes (`None` on a wrong length).
    pub fn from_bytes(b: &[u8]) -> Option<MenuWireItem> {
        if b.len() != MENU_ITEM_LEN {
            return None;
        }
        let rd = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let mut label = [0u8; MENU_LABEL_MAX];
        label.copy_from_slice(&b[13..13 + MENU_LABEL_MAX]);
        Some(MenuWireItem { id: rd(0), parent: rd(4), flags: rd(8), label_len: b[12], label, _pad: [b[37], b[38], b[39]] })
    }
}

/// The fixed record is 40 bytes and a full tree fits one bus body with room.
const _: () = assert!(core::mem::size_of::<MenuWireItem>() == MENU_ITEM_LEN);
const _: () = assert!(MENU_HDR_LEN + MENU_ITEMS_MAX * MENU_ITEM_LEN <= BUS_BODY_MAX);
const _: () = assert!(MENU_ITEMS_MAX <= 255); // the header's count is a u8
const _: () = assert!(input_ev_pack(INPUT_EV_MENU_PICK, 0xFFFF_FFFF) < (1u64 << 63));

#[cfg(test)]
mod appmenu_tests {
    extern crate std;
    use super::*;
    #[test]
    fn appmenu_wire_fits() {
        assert_eq!(MENU_ITEMS_MAX * MENU_ITEM_LEN, 2560);
        let it = MenuWireItem::new(7, 1, MENU_FLAG_CHECKED, b"Run");
        assert_eq!(MenuWireItem::from_bytes(&it.to_bytes()), Some(it));
        std::println!(":: APPMENU: abi items={} wire_bytes={} cap_bytes={} body_max={} -> PASS ::", MENU_ITEMS_MAX, MENU_ITEM_LEN, MENU_ITEMS_MAX * MENU_ITEM_LEN, BUS_BODY_MAX);
    }
}

// =================================================================================================
// PREFS (rmbp-ledger B300): Principia's preference verbs on the v1 wire — additive verb tags, no header
// or ceiling change (the BANDY-2 shape). Fulfilled in-kernel by `crate::prefs::bus_fulfil` over the ONE
// store (`<home>/.config/unaos/preferences.toml`). Bodies (ASCII; a value is a TOML scalar literal):
// GET `<ns>.<key>` -> reply body = the literal, -ENOENT unset; SET `<ns>.<key>` NUL `<literal>` -> empty,
// -EACCES unless the caller runs in the open session; LIST `<ns>` or empty -> `<ns>.<key> = <literal>\n` lines.
// ===================================================================================/// Bus verb: read one preference.
pub const BUS_VERB_PREF_GET: u8 = 16;
/// Bus verb: set one preference (session user only).
pub const BUS_VERB_PREF_SET: u8 = 17;
/// Bus verb: list a namespace (or every namespace).
pub const BUS_VERB_PREF_LIST: u8 = 18;
/// PrefChanged: as a REQUEST, interest registration (body = a `<ns>.<key>` prefix, PREFCHANGED B558 at the
/// file tail); delivered as the unsolicited frame (kind REPLY, corr 0, body `<ns>.<key>` NUL `<literal>`).
pub const BUS_VERB_PREF_CHANGED: u8 = 19;
// BANDY3 (ROADMAP §3b, the fulfiller seam) — fulfiller registration on the wire. A ring-3 program
// registers the verb tags it fulfils; the kernel relays a caller's request to it re-stamped with the
// CALLER's principal (the kernel's stamp, never the caller's claim) and relays the fulfiller's answer
// back as a KERNEL-stamped reply. The verb space splits at 128: `1..=127` is the kernel's (a register
// of any of them is `-EEXIST` — kernel fulfilment wins); `128..=255` is registrable. The correlation id
// of a relay rides the header's `corr` field of the frame the kernel BUILDS for the fulfiller (the
// header is unchanged; see docs/dev/evidence/rmbp-1001/BANDY3.md). Appended at the file tail.
// =================================================================================================

/// Bus verb: register this row as the fulfiller of the verb tags in the body (1..=
/// [`BUS_REG_MAX_PER_ROW`] tags, one byte each, all `>=` [`BUS_VERB_FULFIL_MIN`], no duplicates). Reply:
/// an empty status-0 frame, or `-EINVAL` / [`EEXIST`] / [`ENOSPC`]. A kernel-owned tag at the top of the
/// kernel range, clear of the next-free counter the in-kernel verbs mint from.
pub const BUS_VERB_REGISTER: u8 = 127;
/// The first REGISTRABLE verb tag. Every tag below it is the kernel's.
pub const BUS_VERB_FULFIL_MIN: u8 = 128;
/// Registrations one row may hold.
pub const BUS_REG_MAX_PER_ROW: usize = 8;
/// The ring-3 fulfiller DEMO pair (BANDY3): a preference read answered by `PREFS.ELF` from the registrable
/// range. Principia's real verbs are the kernel-fulfilled `BUS_VERB_PREF_*` (16..=19, PREFS); this pair
/// proves registration and relay, and retires when a ring-3 Principia takes the real tags over.
pub const BUS_VERB_R3PREF_GET: u8 = 128;
/// Principia's preference listing: body = a key prefix (may be empty); reply body = `key=value\n` lines.
pub const BUS_VERB_R3PREF_LIST: u8 = 129;

/// File exists — and, on the bus, "that verb already has a fulfiller" (the kernel, or another live row).
pub const EEXIST: i64 = -17;
/// No space — a full registration table, or a row over [`BUS_REG_MAX_PER_ROW`].
pub const ENOSPC: i64 = -28;
/// Connection reset — the fulfiller a caller was waiting on exited before it answered.
pub const ECONNRESET: i64 = -104;

const _: () = assert!(BUS_VERB_REGISTER < BUS_VERB_FULFIL_MIN);
const _: () = assert!(BUS_VERB_NOTICE < BUS_VERB_REGISTER && BUS_VERB_MENU_GET < BUS_VERB_REGISTER);
const _: () = assert!(BUS_VERB_R3PREF_GET >= BUS_VERB_FULFIL_MIN && BUS_VERB_R3PREF_LIST >= BUS_VERB_FULFIL_MIN);
const _: () = assert!(BUS_REG_MAX_PER_ROW <= u8::MAX as usize);

#[cfg(test)]
mod bandy3_tests {
    extern crate std;
    use super::*;
    #[test]
    fn bandy3_verb_space() {
        // Every in-kernel verb is below the register tag; the registrable range starts right after it.
        for v in [BUS_VERB_LS, BUS_VERB_CAT, BUS_VERB_CP, BUS_VERB_WRITE, BUS_VERB_RM, BUS_VERB_MV, BUS_VERB_NOTICE, BUS_VERB_MENU_PUBLISH, BUS_VERB_MENU_CLEAR, BUS_VERB_MENU_GET] {
            assert!(v < BUS_VERB_REGISTER);
        }
        assert_eq!(BUS_VERB_FULFIL_MIN, BUS_VERB_REGISTER + 1);
        assert_ne!(BUS_VERB_R3PREF_GET, BUS_VERB_R3PREF_LIST);
        // A full registration body fits a frame with room.
        assert!(BUS_REG_MAX_PER_ROW < BUS_BODY_MAX);
        std::println!(":: BANDY3: abi register={} fulfil_min={} pref_get={} pref_list={} max_per_row={} -> PASS ::", BUS_VERB_REGISTER, BUS_VERB_FULFIL_MIN, BUS_VERB_R3PREF_GET, BUS_VERB_R3PREF_LIST, BUS_REG_MAX_PER_ROW);
    }
}

// ATTRSURF (B299) — the typed-attribute surface: five syscalls, five bus verbs, ONE byte layout.
//
// The syscall inputs ARE the bus request bodies and the syscall outputs ARE the bus reply bodies, so
// a program speaks the same bytes either way (the SYS_RENAME / `mv` equivalence, kept on purpose).
// All integers little-endian. Appended at the file tail so no existing line moves.
//
//   value wire   [AttrWireHdr: tag u8, rsv [u8;3] = 0, len u32][len payload bytes]
//                tag 1 int (len 8, i64) · 2 float (len 8, f64) · 3 string (UTF-8) · 4 blob ·
//                5 vector (len % 4 == 0, f32 each); len <= ATTR_VALUE_MAX
//   request      [path_len u16][key_len u16][path][key][value wire — SET only, absent otherwise]
//                path absolute, 1..=ATTR_PATH_MAX; key 0..=ATTR_KEY_MAX (0 only for LIST)
//   LIST reply   repeated [key_len u16][key][value wire]
//   QUERY reply  repeated [id u64][path_len u16][path]
//   STAT reply   UserStat (32 bytes)
// =================================================================================================

/// `SYS_ATTR_SET(req_ptr, req_len) -> 0 / -errno` — set (create or replace) one typed attribute.
pub const SYS_ATTR_SET: u64 = 51;
/// `SYS_ATTR_GET(req_ptr, req_len, out_ptr, out_cap) -> value-wire bytes written / -errno`
/// (`-ENODATA` absent key, `-ERANGE` out too small).
pub const SYS_ATTR_GET: u64 = 52;
/// `SYS_ATTR_LIST(path_ptr, path_len, out_ptr, out_cap) -> bytes written / -errno`.
pub const SYS_ATTR_LIST: u64 = 53;
/// `SYS_QUERY(expr_ptr, expr_len, out_ptr, out_cap) -> bytes written / -errno` — every readable hit.
pub const SYS_QUERY: u64 = 54;
/// `SYS_STAT(path_ptr, path_len, out_ptr) -> 0 / -errno` — writes one [`UserStat`].
pub const SYS_STAT: u64 = 55;

/// Bus verbs, same bodies as the syscalls above (request body = syscall input; reply body = output).
pub const BUS_VERB_ATTR_SET: u8 = 11;
pub const BUS_VERB_ATTR_GET: u8 = 12;
pub const BUS_VERB_ATTR_LIST: u8 = 13;
pub const BUS_VERB_ATTR_QUERY: u8 = 14;
pub const BUS_VERB_ATTR_STAT: u8 = 15;

/// Value tags.
pub const ATTR_TAG_INT: u8 = 1;
pub const ATTR_TAG_FLOAT: u8 = 2;
pub const ATTR_TAG_STR: u8 = 3;
pub const ATTR_TAG_BLOB: u8 = 4;
pub const ATTR_TAG_VECTOR: u8 = 5;

/// Payload ceiling of one value. A SET request at the ceiling still fits one bus body.
pub const ATTR_VALUE_MAX: usize = 3072;
/// Path and key ceilings (each fits the u16 length field with room).
pub const ATTR_PATH_MAX: usize = 255;
pub const ATTR_KEY_MAX: usize = 255;
/// Bytes of the value header.
pub const ATTR_WIRE_HDR_LEN: usize = 8;
/// Bytes of the request's two length fields.
pub const ATTR_REQ_HDR_LEN: usize = 4;
/// Ceiling on an out buffer the kernel will fill (GET/LIST/QUERY) — one bus body.
pub const ATTR_OUT_MAX: usize = BUS_BODY_MAX;

/// `-ERANGE`: the caller's out buffer is smaller than the answer.
pub const ERANGE: i64 = -34;
/// `-ENODATA`: the object has no attribute by that key.
pub const ENODATA: i64 = -61;
/// `-ENOTSUP`: the volume carries no typed attributes (FAT).
pub const ENOTSUP: i64 = -95;
/// `-ENOTDIR` / `-EISDIR` / `-ENODEV` / `-EIO` as the attribute verbs report them.
pub const ENOTDIR: i64 = -20;
pub const EISDIR: i64 = -21;
pub const ENODEV: i64 = -19;
pub const EIO: i64 = -5;

/// The value header, `#[repr(C)]` so a ring-3 program may overlay it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttrWireHdr {
    pub tag: u8,
    pub _rsv: [u8; 3],
    pub len: u32,
}

impl AttrWireHdr {
    pub const fn to_bytes(&self) -> [u8; ATTR_WIRE_HDR_LEN] {
        let l = self.len.to_le_bytes();
        [self.tag, 0, 0, 0, l[0], l[1], l[2], l[3]]
    }
}

/// Validate one value wire at the head of `b`: returns `(tag, payload, bytes consumed)`. Fail-closed:
/// unknown tag, nonzero reserved bytes, a length past the ceiling or past `b`, a scalar whose len is
/// not 8, a vector whose len is not a multiple of 4, a string that is not UTF-8.
pub fn attr_wire_parse(b: &[u8]) -> Result<(u8, &[u8], usize), i64> {
    if b.len() < ATTR_WIRE_HDR_LEN || b[1] != 0 || b[2] != 0 || b[3] != 0 {
        return Err(EINVAL);
    }
    let tag = b[0];
    let len = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
    if len > ATTR_VALUE_MAX || ATTR_WIRE_HDR_LEN + len > b.len() {
        return Err(EINVAL);
    }
    let p = &b[ATTR_WIRE_HDR_LEN..ATTR_WIRE_HDR_LEN + len];
    let ok = match tag {
        ATTR_TAG_INT | ATTR_TAG_FLOAT => len == 8,
        ATTR_TAG_STR => core::str::from_utf8(p).is_ok(),
        ATTR_TAG_BLOB => true,
        ATTR_TAG_VECTOR => len % 4 == 0,
        _ => false,
    };
    if !ok {
        return Err(EINVAL);
    }
    Ok((tag, p, ATTR_WIRE_HDR_LEN + len))
}

/// Split a request: `(path, key, rest)`. `rest` is the value wire for SET and must be EMPTY for the
/// other verbs (the caller checks). Fail-closed on any length that does not fit.
pub fn attr_req_parse(b: &[u8]) -> Result<(&[u8], &[u8], &[u8]), i64> {
    if b.len() < ATTR_REQ_HDR_LEN {
        return Err(EINVAL);
    }
    let pl = u16::from_le_bytes([b[0], b[1]]) as usize;
    let kl = u16::from_le_bytes([b[2], b[3]]) as usize;
    if pl == 0 || pl > ATTR_PATH_MAX || kl > ATTR_KEY_MAX || ATTR_REQ_HDR_LEN + pl + kl > b.len() {
        return Err(EINVAL);
    }
    let path = &b[ATTR_REQ_HDR_LEN..ATTR_REQ_HDR_LEN + pl];
    let key = &b[ATTR_REQ_HDR_LEN + pl..ATTR_REQ_HDR_LEN + pl + kl];
    Ok((path, key, &b[ATTR_REQ_HDR_LEN + pl + kl..]))
}

/// Build a request into `out`; returns its length, or `None` when it does not fit / a field is
/// over its ceiling. `value` is an already-encoded value wire (empty for GET/LIST).
pub fn attr_req_build(path: &[u8], key: &[u8], value: &[u8], out: &mut [u8]) -> Option<usize> {
    let n = ATTR_REQ_HDR_LEN + path.len() + key.len() + value.len();
    if path.is_empty() || path.len() > ATTR_PATH_MAX || key.len() > ATTR_KEY_MAX || n > out.len() {
        return None;
    }
    out[0..2].copy_from_slice(&(path.len() as u16).to_le_bytes());
    out[2..4].copy_from_slice(&(key.len() as u16).to_le_bytes());
    let mut o = ATTR_REQ_HDR_LEN;
    out[o..o + path.len()].copy_from_slice(path);
    o += path.len();
    out[o..o + key.len()].copy_from_slice(key);
    o += key.len();
    out[o..o + value.len()].copy_from_slice(value);
    Some(n)
}

/// `SYS_STAT`'s answer. `flags` bit0 = `id` valid, bit1 = `mtime` valid (unix seconds).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UserStat {
    /// 0 file, 1 directory.
    pub kind: u32,
    pub flags: u32,
    pub size: u64,
    pub id: u64,
    pub mtime: u64,
}
pub const STAT_HAS_ID: u32 = 1;
pub const STAT_HAS_MTIME: u32 = 2;
pub const USER_STAT_LEN: usize = 32;

impl UserStat {
    pub const fn to_bytes(&self) -> [u8; USER_STAT_LEN] {
        let mut b = [0u8; USER_STAT_LEN];
        let (k, f, s, i, m) = (self.kind.to_le_bytes(), self.flags.to_le_bytes(), self.size.to_le_bytes(), self.id.to_le_bytes(), self.mtime.to_le_bytes());
        let mut j = 0;
        while j < 4 { b[j] = k[j]; b[4 + j] = f[j]; j += 1; }
        j = 0;
        while j < 8 { b[8 + j] = s[j]; b[16 + j] = i[j]; b[24 + j] = m[j]; j += 1; }
        b
    }
}

/// The number line moved: `SYS_STAT` is the high-water mark, the next verb minted takes 56.
const _: () = assert!(SYS_ATTR_SET == SYS_RENAME + 1 && SYS_STAT == 55);
const _: () = assert!(core::mem::size_of::<UserStat>() == USER_STAT_LEN);
const _: () = assert!(core::mem::size_of::<AttrWireHdr>() == ATTR_WIRE_HDR_LEN);
/// A SET at every ceiling fits one bus body.
const _: () = assert!(ATTR_REQ_HDR_LEN + ATTR_PATH_MAX + ATTR_KEY_MAX + ATTR_WIRE_HDR_LEN + ATTR_VALUE_MAX <= BUS_BODY_MAX);
const _: () = assert!(BUS_VERB_ATTR_SET > BUS_VERB_NOTICE);

#[cfg(test)]
mod attrsurf_tests {
    extern crate std;
    use super::*;
    #[test]
    fn attr_wire_roundtrip_and_refusals() {
        let mut buf = [0u8; 64];
        let v = 42i64.to_le_bytes();
        let mut val = [0u8; 16];
        val[..8].copy_from_slice(&AttrWireHdr { tag: ATTR_TAG_INT, _rsv: [0; 3], len: 8 }.to_bytes());
        val[8..].copy_from_slice(&v);
        let n = attr_req_build(b"/home/A", b"n", &val, &mut buf).unwrap();
        let (p, k, rest) = attr_req_parse(&buf[..n]).unwrap();
        assert_eq!((p, k), (b"/home/A".as_slice(), b"n".as_slice()));
        let (tag, payload, used) = attr_wire_parse(rest).unwrap();
        assert_eq!((tag, payload, used), (ATTR_TAG_INT, v.as_slice(), 16));
        // refusals
        assert_eq!(attr_wire_parse(&[9, 0, 0, 0, 0, 0, 0, 0]), Err(EINVAL)); // unknown tag
        assert_eq!(attr_wire_parse(&[1, 0, 0, 0, 4, 0, 0, 0, 1, 2, 3, 4]), Err(EINVAL)); // int len 4
        assert_eq!(attr_wire_parse(&[5, 0, 0, 0, 3, 0, 0, 0, 1, 2, 3]), Err(EINVAL)); // vector len 3
        assert_eq!(attr_wire_parse(&[3, 1, 0, 0, 0, 0, 0, 0]), Err(EINVAL)); // reserved byte
        assert_eq!(attr_req_parse(&[0, 0, 0, 0]), Err(EINVAL)); // empty path
        assert_eq!(attr_req_parse(&[5, 0, 0, 0, b'/']), Err(EINVAL)); // path overruns
        let st = UserStat { kind: 1, flags: STAT_HAS_ID, size: 7, id: 9, mtime: 0 }.to_bytes();
        assert_eq!(st[0], 1);
        assert_eq!(st[16], 9);
        std::println!(":: ATTRSURF-ABI: wire hdr={} value_max={} syscalls=51..=55 bus=11..=15 -> PASS ::", ATTR_WIRE_HDR_LEN, ATTR_VALUE_MAX);
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────────
// Multi-frame replies (VEINCORE B304 minted it; LUMENAPP B323 retired the chat verbs 130..=133 that first
// used it, R82 — the flag stays as bus mechanism for any registered fulfiller).
// ─────────────────────────────────────────────────────────────────────────────────────────────────
/// The one POSITIVE reply status: a non-final frame of a multi-frame answer. The relay delivers it WITH
/// its body and keeps the correlation open; status 0 or an errno closes it.
pub const BUS_STATUS_MORE: i32 = 1;
// ==========================================================================================
// NETRING3 (B306) — entropy and name resolution for ring 3, the rungs under a metal HTTPS client.
// Both numbers mean the same verb on both arches. Appended at the file tail so no existing line moves.
// ==========================================================================================
/// `SYS_GETRANDOM(buf, len) -> bytes written / -errno` — fill `buf` from the kernel DRBG (SHA-256,
/// seeded from RDSEED/RDRAND/RNDR plus cycle-counter jitter, reseeded every 64 KiB). At most
/// [`GETRANDOM_MAX`] bytes per call; a short count is a legal answer and ring 3 loops for more.
pub const SYS_GETRANDOM: u64 = 56;
/// Most bytes one `SYS_GETRANDOM` call writes.
pub const GETRANDOM_MAX: usize = 256;
/// `SYS_RESOLVE(name_ptr, name_len, out_ptr) -> 0 / -errno` — resolve a DNS name through the kernel's
/// resolver (the DHCP-leased nameserver, gateway fallback). Writes [`RESOLVE_OUT_LEN`] bytes:
/// `[v4 4][v6 16]` (the v6 slot is zero in v1). `-ENODEV` no network stack / no NIC, `-ENOENT` no
/// answer, `-EINVAL` an empty or over-long name (1..=[`RESOLVE_NAME_MAX`]).
pub const SYS_RESOLVE: u64 = 57;
/// Bytes `SYS_RESOLVE` writes.
pub const RESOLVE_OUT_LEN: usize = 20;
/// Longest name `SYS_RESOLVE` accepts.
pub const RESOLVE_NAME_MAX: usize = 253;
// =================================================================================================
// RING3WIN (rmbp-ledger B316) — the ELF window. A UnaOS ring-3 program gets the address space its ELF
// asks for: beside the classic 16 KiB window at the window base (and the FB hole above it, which is ABI
// and does not move), every address space carries a second window at `base + USER_XWIN_OFF` of
// `USER_WINDOW_BYTES`. An image whose lowest PT_LOAD p_vaddr is `>= USER_XWIN_VA_X86` is placed there
// (p_vaddr = the absolute VA `USER_XWIN_VA_X86 + …`); its stack sits at the top (PT_GNU_STACK p_memsz or
// `USER_STACK_DEFAULT`) and `SYS_SBRK` grows its heap from the page after its highest segment. An image
// linked at 0 keeps the fixed 16 KiB model unchanged, and gets the whole ELF window as its heap.
// arroyo's `USER_WINDOW_BYTES` and the kernel's constant are proven equal to this one by
// `unaos/scripts/window-parity.sh`.
// =================================================================================================

/// Grow (or query, delta 0; or shrink, delta < 0) the caller's heap. Returns the OLD break VA, or a
/// negative errno (`ENOMEM` past the cap / the stack guard / out of frames). Additive after NETRING3's
/// 56 (SYS_GETRANDOM) and 57 (SYS_RESOLVE).
pub const SYS_SBRK: u64 = 58;
/// Out of memory — the ELF window cap, or the kernel heap, refused the request.
pub const ENOMEM: i64 = -12;
/// Byte offset of the ELF window from the ring-3 window base: PD entry 1 of the slot's user PDPT, clear
/// of the 2 MiB the classic window + FB hole live in.
pub const USER_XWIN_OFF: u64 = 0x20_0000;
/// x86_64: the ring-3 window base (USER_BASE, PML4 index 2 = 1 TiB) — the kernel asserts it equals its own.
pub const USER_BASE_X86: u64 = 0x0000_0100_0000_0000;
/// x86_64: the ELF window's absolute VA. An elf-model program LINKS here (`. = 0x10000200000;` in its
/// linker script): its p_vaddr are real addresses, so absolute pointers in its data (vtables, `&str` in
/// statics, `core::fmt`) are correct with no relocation — the linuxabi shape (fixed vaddrs).
pub const USER_XWIN_VA_X86: u64 = USER_BASE_X86 + USER_XWIN_OFF;
/// The ELF window size = the per-program cap (image span + stack + guard, or heap): 64 MiB. WINDOW2
/// (rmbp-ledger B361, R85 "the window will need to be raised, might as well do it now") raised it from
/// RING3WIN's 4 MiB: Holocron's Argon2id runs in ring 3 again, Lumen gets a real face beside TLS. The page
/// tables behind it are taken on demand (x86: one PT per 2 MiB touched; aarch64: one L3), never `.bss`.
pub const USER_WINDOW_BYTES: u64 = 64 << 20;
/// The stack an elf-model program gets when its ELF declares none (no PT_GNU_STACK or p_memsz 0).
pub const USER_STACK_DEFAULT: u64 = 64 << 10;
/// The largest stack an elf-model program may declare.
pub const USER_STACK_MAX: u64 = 1 << 20;
/// The classic fixed program window (code + data + two stack pages) — unchanged since U1a.
pub const USER_FIXED_WINDOW_BYTES: u64 = 16 << 10;

const _: () = assert!(USER_XWIN_OFF % (2 << 20) == 0 && USER_WINDOW_BYTES % (2 << 20) == 0);
const _: () = assert!(USER_STACK_MAX + 4096 < USER_WINDOW_BYTES && USER_STACK_DEFAULT <= USER_STACK_MAX);
const _: () = assert!(SYS_SBRK > SYS_STAT + 2); // 56/57 are NETRING3's

#[cfg(test)]
mod ring3win_tests {
    extern crate std;
    use super::*;
    #[test]
    fn ring3win_window_constants() {
        assert_eq!(SYS_SBRK, 58);
        assert_eq!(USER_WINDOW_BYTES, 67_108_864); // WINDOW2 (B361): 64 MiB
        assert!(USER_XWIN_OFF >= USER_FIXED_WINDOW_BYTES + 0x14_5000); // clear of the FB hole
        assert_eq!(USER_XWIN_VA_X86, 0x0000_0100_0020_0000);
        std::println!(":: RING3WIN-ABI: sbrk={} window={} xwin_off={:#x} -> PASS ::", SYS_SBRK, USER_WINDOW_BYTES, USER_XWIN_OFF);
    }
}
// TRASHTIME (B308) — what a trashed object IS, declared once for both Finders (the kernel's Quarry
// Trash, `fs/trash.rs`, and Matrix's host Finder over a UnaFS vault): three attributes ON the object,
// found by one query scoped to `/home/<user>/.Trash/`. Strings, not code: zero bytes in an EL0 blob.
/// The original absolute path (String).
pub const ATTR_KEY_TRASH_ORIGIN: &str = attr_keys::TRASH_ORIGIN;
/// When it was trashed, unix seconds (Int).
pub const ATTR_KEY_TRASH_TIME: &str = attr_keys::TRASH_TIME;
/// The session user who trashed it (String).
pub const ATTR_KEY_TRASH_BY: &str = attr_keys::TRASH_BY;
/// The Trash folder's name under the user's home.
pub const TRASH_DIR_NAME: &str = ".Trash";
/// The listing query (every object carrying an origin; callers scope it to their Trash folder).
pub const TRASH_QUERY: &str = "una:trash-origin != \"\"";
// EXECNAME (B322, R82) — a ring-3 program DECLARES how it is launched, in its own image: one ELF note
// in section `.note.unaos.app` (SHT_NOTE, allocated, kept by each x86 link script under a PT_NOTE
// header). Name "UnaOS" (namesz 6, padded to 8), type APP_NOTE_TYPE, desc one LE u32 of APP_FLAG_*.
// The shell reads it (`midden_core::app_note_flags`) when a bare name resolves to a program: WINDOWED or
// RESIDENT detaches (the `bg` path: job row, window title), otherwise the program runs in the foreground
// (the `run` path). A missing note is flags 0 — foreground. Zero code in an EL0 blob: a const struct.
/// The note's section name (the user crates' `#[link_section]`).
pub const APP_NOTE_SECTION: &str = ".note.unaos.app";
/// The note's owner name, NUL-terminated as the ELF note format counts it (namesz = 6).
pub const APP_NOTE_NAME: &[u8; 6] = b"UnaOS\0";
/// The note's type: the launch-flags record.
pub const APP_NOTE_TYPE: u32 = 1;
/// The program creates a window (SYS_WIN_CREATE): a bare-name launch detaches.
pub const APP_FLAG_WINDOWED: u32 = 1 << 0;
/// The program stays running to serve (a bus fulfiller, e.g. PREFS.ELF): a bare-name launch detaches.
pub const APP_FLAG_RESIDENT: u32 = 1 << 1;
/// The whole note record exactly as it lies in the image (24 bytes, 4-aligned).
#[repr(C, align(4))]
pub struct AppNote {
    pub namesz: u32,
    pub descsz: u32,
    pub ntype: u32,
    pub name: [u8; 8],
    pub desc: u32,
}
impl AppNote {
    /// The note a program with `flags` carries:
    /// `#[used] #[link_section = ".note.unaos.app"] static APP_NOTE: AppNote = AppNote::new(..);`
    pub const fn new(flags: u32) -> Self {
        let n = APP_NOTE_NAME;
        AppNote { namesz: 6, descsz: 4, ntype: APP_NOTE_TYPE, name: [n[0], n[1], n[2], n[3], n[4], n[5], 0, 0], desc: flags }
    }
}
const _: () = assert!(core::mem::size_of::<AppNote>() == 24);

// SETTINGSBUS (rmbp-ledger B337) — Principia's ring-3 WRITE tag beside BANDY3's read pair. The kernel's
// preference client (`prefs_client.rs`) offers every PREF_SET to whoever holds this tag (PREFS.ELF) before
// the kernel fulfiller answers; body = the PREF_SET body (`<ns>.<key>` NUL `<TOML literal>`), reply empty
// or an errno. Retires with the read pair when a ring-3 Principia takes 16..=19 over. Appended at the tail.
pub const BUS_VERB_R3PREF_SET: u8 = 130;
const _: () = assert!(BUS_VERB_R3PREF_SET >= BUS_VERB_FULFIL_MIN && BUS_VERB_R3PREF_SET != BUS_VERB_R3PREF_GET && BUS_VERB_R3PREF_SET != BUS_VERB_R3PREF_LIST);
// SELFDIAG (rmbp-ledger B324, R82) — whole-path file I/O for ring 3, fulfilled by the kernel over the VFS
// (the ATTRSURF pattern: one request buffer, the kernel resolves the path in the live namespace). The
// diagnosis program (APPS/DIAG.ELF) reads the boot log, the owners table and the selfhost tree, and writes
// its record and the patched tree. Under the kernel feature `selfdiag` (x86); off, the numbers fall to the
// unknown-syscall default. Appended at the file tail so no existing line moves.
//
//   request  [path_len u16][flags u16][rsv u32 = 0][offset u64][path][data — WRITE only]
//            path absolute, 1..=PATH_IO_PATH_MAX, no `..` component; data 0..=PATH_IO_MAX
/// `SYS_PATH_READ(req_ptr, req_len, out_ptr, out_cap) -> bytes read / -errno` (0 = end of file). At most
/// `PATH_IO_MAX` bytes per call from `offset`.
pub const SYS_PATH_READ: u64 = 59;
/// `SYS_PATH_WRITE(req_ptr, req_len) -> bytes written / -errno`. Writes `data` at `offset` (the file must
/// exist and `offset <= size`), or with [`PATH_W_TRUNC`] creates-or-truncates first (offset must be 0).
/// [`PATH_W_UNLINK`] removes the file (empty data). [`PATH_W_MKDIRS`] creates missing parent directories.
pub const SYS_PATH_WRITE: u64 = 60;
pub const PATH_W_TRUNC: u16 = 1 << 0;
pub const PATH_W_MKDIRS: u16 = 1 << 1;
pub const PATH_W_UNLINK: u16 = 1 << 2;
/// Bytes of the request header.
pub const PATH_IO_HDR_LEN: usize = 16;
/// Path ceiling.
pub const PATH_IO_PATH_MAX: usize = 255;
/// Data ceiling per call (read or write).
pub const PATH_IO_MAX: usize = 32 * 1024;
const _: () = assert!(SYS_PATH_READ == SYS_SBRK + 1 && SYS_PATH_WRITE == SYS_PATH_READ + 1);
// =================================================================================================
// RING3ABI2 (rmbp-ledger B333) — the ring-3 surface's loose ends: argv/envp (the ARGS PAGE), who am I
// (`SYS_WHOAMI`), and the aarch64 twin of the ELF window. Appended at the file tail; no line above moves.
// Design: docs/dev/evidence/rmbp-1005/RING3ABI2.md.
// =================================================================================================
//
// THE ARGS PAGE. Every address space a loader places carries one read-only page at a FIXED VA:
// `USER_ARGS_VA` = (x86) `USER_BASE_X86 + USER_ARGS_OFF` — the last page of the slot's first 2 MiB,
// above the FB hole and below the ELF window, the same VA in the fixed, flat and elf models — and
// (aarch64) `USER_EXT_BASE_ARM + USER_ARGS_OFF`, the same offset in the slot's EXTENSION GiB (see
// `USER_EXT_BASE_ARM`). The kernel writes it before the program's first instruction; ring 3 reads it
// (it is never a legal syscall OUTPUT buffer; it IS a legal input, so `argv[i]` may be handed straight
// to `SYS_OPEN`/`SYS_RESOLVE`). Layout, all little-endian, at most `USER_ARGS_BYTES`:
//
//     +0   u32  ARGS_MAGIC ("ARGS")
//     +4   u32  argc (0..=ARGS_MAX; 0 = launched by a path that passes none, e.g. a kernel fixture)
//     +8   u64  window_base — the classic window base VA (the FB landmarks hang off it: +0x4000 info
//               page, +0x5000 surface slot 0). An elf-model program cannot derive it from `_start`.
//     +16  u64  argv[0..argc] — ABSOLUTE ring-3 VAs of NUL-terminated strings inside this page
//     ...  u64  0 (the argv terminator; envp is empty in v1 and follows as one more 0)
//     ...  u8   the strings, NUL-joined, in argv order
//
// argv[0] is the word that named the program (`net`, or the path given to `run`/`bg`).

/// `SYS_WHOAMI(buf, len) -> bytes written / -errno` — who the CALLER runs as: `[WhoAmIHdr][name][home]`
/// (see [`whoami_build`]). `-ENOENT` no session (an anonymous program), `-ERANGE` a buffer shorter than
/// the record, `-EFAULT` a bad buffer. Both arches dispatch it.
pub const SYS_WHOAMI: u64 = 61; // merge12 fold: 59/60 are SELFDIAG's SYS_PATH_READ/WRITE; WHOAMI moved from 59
/// Byte offset of the args page from the window base (x86) / the extension base (aarch64).
pub const USER_ARGS_OFF: u64 = 0x1F_F000;
/// The args page is one page.
pub const USER_ARGS_BYTES: usize = 4096;
/// The most argv words one launch passes.
pub const ARGS_MAX: usize = 32;
/// The args page's first word.
pub const ARGS_MAGIC: u32 = u32::from_le_bytes(*b"ARGS");
/// The fixed header before `argv[]`.
pub const ARGS_HDR_LEN: usize = 16;
/// aarch64: the EXTENSION base — L1 entry 481 of every slot's own TTBR0 table (1 GiB at 481 GiB). The
/// classic aarch64 window has no fixed VA on the Pi (it is the identity PA of a kernel `.bss` anchor), so
/// an image that LINKS at an absolute address needs a VA that is the same on every board and that no
/// kernel mapping can reach: above every identity window (Pi RAM GiB 0..=3, Orin DRAM and PCIe below
/// ~200 GiB, the Orin's own classic window at 480 GiB) and below the 512 GiB ceiling of the 39-bit
/// TTBR0 VA (T0SZ = 25). Inside it the x86 offsets are reused verbatim: args page at +`USER_ARGS_OFF`,
/// ELF window at +`USER_XWIN_OFF` for `USER_WINDOW_BYTES`.
pub const USER_EXT_BASE_ARM: u64 = 481 << 30;
/// aarch64: the ELF window's absolute VA — an elf-model aarch64 image links here.
pub const USER_XWIN_VA_ARM: u64 = USER_EXT_BASE_ARM + USER_XWIN_OFF;
/// x86_64: the args page VA.
pub const USER_ARGS_VA_X86: u64 = USER_BASE_X86 + USER_ARGS_OFF;
/// aarch64: the args page VA.
pub const USER_ARGS_VA_ARM: u64 = USER_EXT_BASE_ARM + USER_ARGS_OFF;
/// The args page VA on the arch this crate is built for.
#[cfg(target_arch = "aarch64")]
pub const USER_ARGS_VA: u64 = USER_ARGS_VA_ARM;
#[cfg(not(target_arch = "aarch64"))]
pub const USER_ARGS_VA: u64 = USER_ARGS_VA_X86;
/// The ELF window VA on the arch this crate is built for.
#[cfg(target_arch = "aarch64")]
pub const USER_XWIN_VA: u64 = USER_XWIN_VA_ARM;
#[cfg(not(target_arch = "aarch64"))]
pub const USER_XWIN_VA: u64 = USER_XWIN_VA_X86;

const _: () = assert!(USER_ARGS_OFF + USER_ARGS_BYTES as u64 <= USER_XWIN_OFF); // below the ELF window
const _: () = assert!(USER_ARGS_OFF >= USER_FIXED_WINDOW_BYTES + 0x14_5000); // above the FB hole
const _: () = assert!(USER_EXT_BASE_ARM % (1 << 30) == 0 && (USER_EXT_BASE_ARM >> 30) < 512);
const _: () = assert!(ARGS_HDR_LEN + (ARGS_MAX + 2) * 8 < USER_ARGS_BYTES);
const _: () = assert!(SYS_WHOAMI == SYS_SBRK + 3);

/// Lay out the args page for `words` into `out` (>= `USER_ARGS_BYTES`, zeroed by the caller or not —
/// every byte up to the returned length is written, the rest is zeroed). `page_va` is the VA the page
/// is mapped at in ring 3 (the argv pointers are absolute). `None` = more than `ARGS_MAX` words or the
/// strings do not fit; the kernel then refuses the launch rather than truncate a command line.
pub fn args_build(page_va: u64, window_base: u64, words: &[&str], out: &mut [u8]) -> Option<usize> {
    if words.len() > ARGS_MAX || out.len() < USER_ARGS_BYTES {
        return None;
    }
    let out = &mut out[..USER_ARGS_BYTES];
    for b in out.iter_mut() {
        *b = 0;
    }
    out[0..4].copy_from_slice(&ARGS_MAGIC.to_le_bytes());
    out[4..8].copy_from_slice(&(words.len() as u32).to_le_bytes());
    out[8..16].copy_from_slice(&window_base.to_le_bytes());
    let mut s = ARGS_HDR_LEN + (words.len() + 2) * 8; // argv[], its 0, envp's 0
    for (i, w) in words.iter().enumerate() {
        let b = w.as_bytes();
        if b.contains(&0) {
            return None;
        }
        let end = s.checked_add(b.len())?.checked_add(1)?;
        if end > USER_ARGS_BYTES {
            return None;
        }
        let p = ARGS_HDR_LEN + i * 8;
        out[p..p + 8].copy_from_slice(&(page_va + s as u64).to_le_bytes());
        out[s..s + b.len()].copy_from_slice(b);
        s = end; // the NUL is already there
    }
    Some(s)
}

/// A parsed args page. Every read is bounds-checked against the page, so a corrupt page is `None`, never
/// a fault.
#[derive(Clone, Copy)]
pub struct Args<'a> {
    page: &'a [u8],
    va: u64,
}

impl<'a> Args<'a> {
    /// Parse `page` (the args page's bytes) mapped at `va`. `None` if the magic or the count is wrong.
    pub fn parse(page: &'a [u8], va: u64) -> Option<Self> {
        if page.len() < ARGS_HDR_LEN || page[0..4] != ARGS_MAGIC.to_le_bytes() {
            return None;
        }
        let a = Args { page, va };
        if a.argc() > ARGS_MAX {
            return None;
        }
        Some(a)
    }
    fn u64_at(&self, o: usize) -> Option<u64> {
        let s = self.page.get(o..o + 8)?;
        Some(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
    }
    /// The word count.
    pub fn argc(&self) -> usize {
        u32::from_le_bytes([self.page[4], self.page[5], self.page[6], self.page[7]]) as usize
    }
    /// The classic window base (the FB landmarks' anchor).
    pub fn window_base(&self) -> u64 {
        self.u64_at(8).unwrap_or(0)
    }
    /// Word `i` (without its NUL), or `None` past `argc` or for a pointer outside the page.
    pub fn get(&self, i: usize) -> Option<&'a [u8]> {
        if i >= self.argc().min(ARGS_MAX) {
            return None;
        }
        let p = self.u64_at(ARGS_HDR_LEN + i * 8)?;
        let off = p.checked_sub(self.va)? as usize;
        let tail = self.page.get(off..)?;
        let n = tail.iter().position(|&c| c == 0)?;
        Some(&tail[..n])
    }
    /// The ring-3 VA of word `i` (to hand a syscall the string in place).
    pub fn ptr(&self, i: usize) -> Option<u64> {
        self.get(i)?;
        self.u64_at(ARGS_HDR_LEN + i * 8)
    }
}

/// RING 3 ONLY: this program's args page, read in place at [`USER_ARGS_VA`]. `None` when the page does
/// not carry the magic (a loader that did not place one).
///
/// The ONE unsafe item in this crate. It is sound under the loader contract above: every address space
/// a UnaOS loader places maps `USER_ARGS_BYTES` readable bytes at `USER_ARGS_VA`, read-only to ring 3
/// and written only before the program's first instruction, so a `'static` shared slice over it is never
/// aliased by a writer. Compiled only for `target_os = "none"` (the ring-3 and kernel targets); the host
/// build of this crate has no such page and no such function.
#[cfg(target_os = "none")]
#[allow(unsafe_code)]
pub fn args() -> Option<Args<'static>> {
    // SAFETY: see the doc above — a mapped, read-only, never-rewritten page for the program's lifetime.
    let page: &'static [u8] = unsafe { core::slice::from_raw_parts(USER_ARGS_VA as *const u8, USER_ARGS_BYTES) };
    Args::parse(page, USER_ARGS_VA)
}

/// The `SYS_WHOAMI` record header: uid, gid (UnaOS has no group store; a user's group is its own uid),
/// and the two lengths that follow it (`name` then `home`, no NULs).
pub const WHOAMI_HDR_LEN: usize = 16;
/// The longest record `SYS_WHOAMI` writes (a 255-byte name and a 255-byte home).
pub const WHOAMI_MAX: usize = WHOAMI_HDR_LEN + 255 + 255;

/// Encode a `SYS_WHOAMI` answer: `[uid u32][gid u32][name_len u16][home_len u16][rsvd u32][name][home]`.
pub fn whoami_build(uid: u32, gid: u32, name: &[u8], home: &[u8], out: &mut [u8]) -> Option<usize> {
    if name.len() > 255 || home.len() > 255 {
        return None;
    }
    let n = WHOAMI_HDR_LEN + name.len() + home.len();
    let o = out.get_mut(..n)?;
    o[0..4].copy_from_slice(&uid.to_le_bytes());
    o[4..8].copy_from_slice(&gid.to_le_bytes());
    o[8..10].copy_from_slice(&(name.len() as u16).to_le_bytes());
    o[10..12].copy_from_slice(&(home.len() as u16).to_le_bytes());
    o[12..16].copy_from_slice(&[0; 4]);
    o[16..16 + name.len()].copy_from_slice(name);
    o[16 + name.len()..n].copy_from_slice(home);
    Some(n)
}

/// A decoded `SYS_WHOAMI` answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WhoAmI<'a> {
    pub uid: u32,
    pub gid: u32,
    pub name: &'a [u8],
    pub home: &'a [u8],
}

/// Decode the bytes `SYS_WHOAMI` wrote.
pub fn whoami_parse(b: &[u8]) -> Option<WhoAmI<'_>> {
    let h = b.get(..WHOAMI_HDR_LEN)?;
    let uid = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
    let gid = u32::from_le_bytes([h[4], h[5], h[6], h[7]]);
    let nl = u16::from_le_bytes([h[8], h[9]]) as usize;
    let hl = u16::from_le_bytes([h[10], h[11]]) as usize;
    let name = b.get(WHOAMI_HDR_LEN..WHOAMI_HDR_LEN + nl)?;
    let home = b.get(WHOAMI_HDR_LEN + nl..WHOAMI_HDR_LEN + nl + hl)?;
    Some(WhoAmI { uid, gid, name, home })
}

#[cfg(test)]
mod ring3abi2_tests {
    extern crate std;
    use super::*;
    #[test]
    fn args_page_roundtrip_and_refusals() {
        let mut page = [0xAAu8; USER_ARGS_BYTES];
        let n = args_build(USER_ARGS_VA_X86, USER_BASE_X86, &["net", "example.com"], &mut page).unwrap();
        assert!(n < 128);
        let a = Args::parse(&page, USER_ARGS_VA_X86).unwrap();
        assert_eq!(a.argc(), 2);
        assert_eq!(a.window_base(), USER_BASE_X86);
        assert_eq!(a.get(0), Some(b"net".as_slice()));
        assert_eq!(a.get(1), Some(b"example.com".as_slice()));
        assert_eq!(a.get(2), None);
        let p1 = a.ptr(1).unwrap();
        assert!(p1 > USER_ARGS_VA_X86 && p1 < USER_ARGS_VA_X86 + USER_ARGS_BYTES as u64);
        // argv terminator and the empty envp
        assert_eq!(&page[ARGS_HDR_LEN + 16..ARGS_HDR_LEN + 32], &[0u8; 16]);
        // zero words still carries the header (the window base)
        args_build(USER_ARGS_VA_ARM, 0x4020_0000, &[], &mut page).unwrap();
        let a = Args::parse(&page, USER_ARGS_VA_ARM).unwrap();
        assert_eq!((a.argc(), a.window_base()), (0, 0x4020_0000));
        // refusals: too many words, a word with a NUL, strings past the page, a bad magic
        let many = ["x"; ARGS_MAX + 1];
        assert!(args_build(USER_ARGS_VA_X86, 0, &many, &mut page).is_none());
        assert!(args_build(USER_ARGS_VA_X86, 0, &["a\0b"], &mut page).is_none());
        let big = std::string::String::from_utf8(std::vec![b'z'; 4000]).unwrap();
        assert!(args_build(USER_ARGS_VA_X86, 0, &[big.as_str(), big.as_str()], &mut page).is_none());
        let mut bad = page;
        bad[0] = 0;
        assert!(Args::parse(&bad, USER_ARGS_VA_X86).is_none());
        // a pointer outside the page is None, never a panic
        let mut evil = [0u8; USER_ARGS_BYTES];
        args_build(USER_ARGS_VA_X86, 0, &["a"], &mut evil).unwrap();
        evil[16..24].copy_from_slice(&(USER_ARGS_VA_X86 + 0x10_000).to_le_bytes());
        assert_eq!(Args::parse(&evil, USER_ARGS_VA_X86).unwrap().get(0), None);
        std::println!(":: RING3ABI2-ABI: args_va_x86={:#x} args_va_arm={:#x} xwin_arm={:#x} whoami={} -> PASS ::", USER_ARGS_VA_X86, USER_ARGS_VA_ARM, USER_XWIN_VA_ARM, SYS_WHOAMI);
    }
    #[test]
    fn whoami_roundtrip() {
        let mut b = [0u8; WHOAMI_MAX];
        let n = whoami_build(7, 7, b"peter", b"/home/peter", &mut b).unwrap();
        let w = whoami_parse(&b[..n]).unwrap();
        assert_eq!(w, WhoAmI { uid: 7, gid: 7, name: b"peter", home: b"/home/peter" });
        assert!(whoami_build(1, 1, b"x", b"/home/x", &mut [0u8; 8]).is_none());
        assert!(whoami_parse(&b[..n - 1]).is_none());
    }
}
// VEINTLS (LEDGER SR36) — wall-clock time for ring 3. A TLS client checks every certificate's validity
// window against NOW (RFC 5280 §6.1.3 (a)(2)), and ring 3 had only SYS_GETINFO's boot-relative ticks.
// `SYS_TIME() -> UTC Unix seconds (>= 0) / -EAGAIN` — the kernel's civil clock (`clock::unix_now`: the
// RTC or SNTP anchor plus the monotonic counter since). -EAGAIN while the clock has never been anchored
// this boot: a caller that needs the time (certificate checks) must refuse rather than guess.
// merge12 fold: 59/60 are SELFDIAG's path verbs, 61 WHOAMI, 62 PROF; this verb is 63.
/// `SYS_TIME() -> unix seconds / -EAGAIN` (VEINTLS, SR36). Both arches, unconditional.
pub const SYS_TIME: u64 = 63; // merge12 fold: 59/60 SELFDIAG, 61 WHOAMI, 62 PROF (PROFILE2), 63 TIME
const _: () = assert!(SYS_TIME == SYS_SBRK + 5);
// =================================================================================================
// PROFILE2 (rmbp-ledger B340, M5) — `SYS_PROF`: a program profiles itself. The kernel's sampler (the
// `prof` verb's rings) is shared: `OP_START` arms it at the tick rate when idle (the caller then owns the
// run), `OP_STOP` disarms a run the caller owns, `OP_READ` copies the caller's OWN samples (its tid, or
// its program id) into `buf` as `Sample` records — a bounded copy, at most `READ_MAX` records and never
// more than `len` bytes — and `OP_STATUS` returns how many the caller has. 62 sits clear of the numbers
// other arcs of this wave hold (59..61).
// =================================================================================================

/// `SYS_PROF(op, buf, len) -> i64` — see [`prof`].
pub const SYS_PROF: u64 = 62;

/// The `SYS_PROF` vocabulary.
pub mod prof {
    /// Arm the sampler at the tick rate if idle; returns the armed rate in Hz.
    pub const OP_START: u64 = 0;
    /// Disarm a run the caller armed; returns 0, or 1 when the run is not the caller's (left armed).
    pub const OP_STOP: u64 = 1;
    /// Copy the caller's own samples into `buf` (at most `len / SAMPLE_BYTES`, at most `READ_MAX`);
    /// returns the record count, or -14 (`EFAULT`) for a buffer the kernel could not write.
    pub const OP_READ: u64 = 2;
    /// The caller's sample count in the current (or last) run.
    pub const OP_STATUS: u64 = 3;
    /// INPUTSTALL (rmbp-ledger B375): a program NOTES one of its own events to the kernel's instrument —
    /// `SYS_PROF(OP_NOTE, kind, value)`, returns 0 (`-22` for an unknown kind). The kernel lines the note up
    /// beside its own stall columns (`[lag] stall … strand=`); nothing is stored per program.
    pub const OP_NOTE: u64 = 4;
    /// `OP_NOTE` kind: one presented frame; `value != 0` when the frame stranded (a worker band released and
    /// not started inside the barrier's yield budget — the vug's `strand=`).
    pub const NOTE_FRAME: u64 = 1;
    /// Records one `OP_READ` copies at most.
    pub const READ_MAX: usize = 512;
    /// Bytes of one [`Sample`] on the wire.
    pub const SAMPLE_BYTES: usize = 24;

    /// One sample: the interrupted PC, the first caller the kernel's frame walk found (0 when none —
    /// ring-3 samples are not walked), the task, its ring (0 or 3), CPU, walk depth and program id.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Sample {
        pub rip: u64,
        pub caller: u64,
        pub tid: u32,
        pub ring: u8,
        pub cpu: u8,
        pub depth: u8,
        pub prog: u8,
    }

    impl Sample {
        /// The little-endian wire form (`SAMPLE_BYTES`). `const fn`: this crate contributes no code.
        pub const fn to_bytes(&self) -> [u8; SAMPLE_BYTES] {
            let mut b = [0u8; SAMPLE_BYTES];
            let (r, c, t) = (self.rip.to_le_bytes(), self.caller.to_le_bytes(), self.tid.to_le_bytes());
            let mut i = 0;
            while i < 8 {
                b[i] = r[i];
                b[8 + i] = c[i];
                if i < 4 {
                    b[16 + i] = t[i];
                }
                i += 1;
            }
            b[20] = self.ring;
            b[21] = self.cpu;
            b[22] = self.depth;
            b[23] = self.prog;
            b
        }

        /// Decode one record (`None` for a short slice).
        pub const fn from_bytes(b: &[u8]) -> Option<Self> {
            if b.len() < SAMPLE_BYTES {
                return None;
            }
            Some(Self {
                rip: u64::from_le_bytes(le8(b, 0)),
                caller: u64::from_le_bytes(le8(b, 8)),
                tid: u32::from_le_bytes([b[16], b[17], b[18], b[19]]),
                ring: b[20],
                cpu: b[21],
                depth: b[22],
                prog: b[23],
            })
        }
    }

    const fn le8(b: &[u8], o: usize) -> [u8; 8] {
        [b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7]]
    }

    const _: () = assert!(core::mem::size_of::<Sample>() == SAMPLE_BYTES);

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn sample_round_trips() {
            let s = Sample { rip: 0x1000_0020_0040, caller: 0xffff_8000_0000_1234, tid: 77, ring: 3, cpu: 5, depth: 0, prog: 2 };
            assert_eq!(Sample::from_bytes(&s.to_bytes()), Some(s));
            assert_eq!(Sample::from_bytes(&[0u8; SAMPLE_BYTES - 1]), None);
        }
    }
}
// LUMENUX (rmbp-ledger B348) — the ring-3 CLIPBOARD, the two verbs `video/clipboard.rs` named and did not build.
// Over the kernel's one session-owned text buffer (`video::clipboard::set`/`get`): text only (printable ASCII,
// `\n`, `\t`), at most [`CLIP_CAP`] bytes, refused rather than truncated. OWNERSHIP (the question clipboard.rs
// left open): only the program holding KEYBOARD FOCUS may set or read it (`-EACCES` otherwise), so a background
// program can neither overwrite nor read what the operator copied. 59..=62 are taken on exec-rmbp-merge12
// (SELFDIAG's SYS_PATH_READ/WRITE, RING3ABI2's SYS_WHOAMI, PROFILE2's SYS_PROF, VEINTLS's SYS_TIME is 63), hence 64/65. x86 dispatches
// them; elsewhere they fall to the unknown-syscall default. Appended at the file tail so no existing line moves.
/// `SYS_CLIP_SET(ptr, len) -> len / -errno` — replace the clipboard. `-EINVAL` a non-text byte or
/// `len > CLIP_CAP`, `-EACCES` not the focused program, `-EFAULT` a bad buffer. `len == 0` clears it.
pub const SYS_CLIP_SET: u64 = 64; // merge12 fold: 63 is VEINTLS's SYS_TIME
/// `SYS_CLIP_GET(ptr, cap) -> len / -errno` — copy the clipboard out. `-ERANGE` when `cap` is shorter than
/// the content (nothing is copied: ask again with `CLIP_CAP`), `-EACCES` not the focused program.
pub const SYS_CLIP_GET: u64 = 65;
/// The clipboard's capacity (the kernel's `video::clipboard::CLIP_CAP`; `tests lumen` asserts they agree).
pub const CLIP_CAP: usize = 4096;
// =================================================================================================
// HOLOCRON2 (rmbp-ledger B355) — what the metal's secrets handler (APPS/HOLOCRON.ELF) needs from the kernel.
// Design: docs/dev/evidence/rmbp-1005/HOLOCRON2.md. Appended at the file tail so no existing line moves.
//
// SYS_KDF: Argon2id (RFC 9106, v0x13) computed by the kernel through `holocron_core::cc::CryptoCore` (the
// ONE implementation: CRYPTOCORE's), because the ring key's floor (19 MiB) and default (64 MiB) do not fit
// the 4 MiB ring-3 ELF window. Request, little-endian:
//     [m_kib u32][t u32][p u32][pw_len u16][salt_len u16][password][salt]
// Output: exactly KDF_OUT_LEN bytes at `out`. `-EINVAL` parameters outside [floor, KDF_*_MAX] or lengths
// outside the caps, `-ENOMEM` the kernel heap could not hold the memory blocks, `-EFAULT` a bad buffer.
// x86_64 under the kernel feature `lumen`; elsewhere the unknown-syscall default.
// =================================================================================================

/// `SYS_KDF(req_ptr, req_len, out_ptr, out_len) -> 0 / -errno` — see the block above.
pub const SYS_KDF: u64 = 66; // after LUMENUX's SYS_CLIP_GET (65)
/// Request header bytes.
pub const KDF_HDR_LEN: usize = 16;
/// Password ceiling.
pub const KDF_PW_MAX: usize = 1024;
/// Salt ceiling.
pub const KDF_SALT_MAX: usize = 64;
/// Output bytes (the ring key).
pub const KDF_OUT_LEN: usize = 32;
/// Parameter floor (holocron_core `KdfParams::FLOOR`, the OWASP 2023 Argon2id floor): 19 MiB, t 2, p 1.
pub const KDF_M_KIB_MIN: u32 = 19 * 1024;
pub const KDF_T_MIN: u32 = 2;
/// Parameter ceilings (RFC 9106 §4's second recommended option is 64 MiB, t 3, p 4).
pub const KDF_M_KIB_MAX: u32 = 1 << 16;
pub const KDF_T_MAX: u32 = 10;
pub const KDF_P_MAX: u32 = 8;
/// HOLOCRON2: `SYS_PATH_READ` flag — read a DIRECTORY's entry names (`\n`-joined, a directory with a trailing
/// `/`) from `offset` of that listing; only inside the caller's own home. Without it a directory is `-EISDIR`.
pub const PATH_R_LIST: u16 = 1 << 3;
/// Holocron's bus verbs (holocron_core::wire, SecretGet..Status), BANDY3's registrable range.
pub const BUS_VERB_HOLOCRON_FIRST: u8 = 144;
pub const BUS_VERB_HOLOCRON_LAST: u8 = 151;
const _: () = assert!(SYS_KDF == SYS_CLIP_GET + 1);
const _: () = assert!(BUS_VERB_HOLOCRON_FIRST >= BUS_VERB_FULFIL_MIN && (BUS_VERB_HOLOCRON_LAST - BUS_VERB_HOLOCRON_FIRST) as usize + 1 == BUS_REG_MAX_PER_ROW);
const _: () = assert!(PATH_R_LIST & (PATH_W_TRUNC | PATH_W_MKDIRS | PATH_W_UNLINK) == 0);

/// Encode a `SYS_KDF` request into `out`; the length, or `None` when a length is over its cap.
pub fn kdf_request(m_kib: u32, t: u32, p: u32, password: &[u8], salt: &[u8], out: &mut [u8]) -> Option<usize> {
    if password.len() > KDF_PW_MAX || salt.len() > KDF_SALT_MAX {
        return None;
    }
    let n = KDF_HDR_LEN + password.len() + salt.len();
    let o = out.get_mut(..n)?;
    o[0..4].copy_from_slice(&m_kib.to_le_bytes());
    o[4..8].copy_from_slice(&t.to_le_bytes());
    o[8..12].copy_from_slice(&p.to_le_bytes());
    o[12..14].copy_from_slice(&(password.len() as u16).to_le_bytes());
    o[14..16].copy_from_slice(&(salt.len() as u16).to_le_bytes());
    o[16..16 + password.len()].copy_from_slice(password);
    o[16 + password.len()..n].copy_from_slice(salt);
    Some(n)
}

/// Decode a `SYS_KDF` request: `(m_kib, t, p, password, salt)`; `None` when malformed or out of range.
pub fn kdf_parse(b: &[u8]) -> Option<(u32, u32, u32, &[u8], &[u8])> {
    let h = b.get(..KDF_HDR_LEN)?;
    let u = |o: usize| u32::from_le_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]);
    let (m, t, p) = (u(0), u(4), u(8));
    let pl = u16::from_le_bytes([h[12], h[13]]) as usize;
    let sl = u16::from_le_bytes([h[14], h[15]]) as usize;
    if b.len() != KDF_HDR_LEN + pl + sl || pl > KDF_PW_MAX || sl > KDF_SALT_MAX || sl < 8 {
        return None;
    }
    if !(KDF_M_KIB_MIN..=KDF_M_KIB_MAX).contains(&m) || !(KDF_T_MIN..=KDF_T_MAX).contains(&t) || !(1..=KDF_P_MAX).contains(&p) || m < 8 * p {
        return None;
    }
    Some((m, t, p, &b[KDF_HDR_LEN..KDF_HDR_LEN + pl], &b[KDF_HDR_LEN + pl..]))
}

#[cfg(test)]
mod holocron2_tests {
    extern crate std;
    use super::*;
    #[test]
    fn kdf_request_roundtrip_and_bounds() {
        let mut b = [0u8; 128];
        let n = kdf_request(1 << 16, 3, 4, b"pw", &[7u8; 16], &mut b).unwrap();
        assert_eq!(kdf_parse(&b[..n]), Some((1 << 16, 3, 4, &b"pw"[..], &[7u8; 16][..])));
        let n = kdf_request(1024, 3, 1, b"pw", &[7u8; 16], &mut b).unwrap();
        assert_eq!(kdf_parse(&b[..n]), None, "below the floor");
        let n = kdf_request(1 << 17, 3, 1, b"pw", &[7u8; 16], &mut b).unwrap();
        assert_eq!(kdf_parse(&b[..n]), None, "over the ceiling");
        std::println!(":: HOLOCRON2-ABI: kdf={} path_r_list={} verbs={}..={} -> PASS ::", SYS_KDF, PATH_R_LIST, BUS_VERB_HOLOCRON_FIRST, BUS_VERB_HOLOCRON_LAST);
    }
}
// =================================================================================================
// WINDOW2 (rmbp-ledger B361, R85) — the ring-3 window raised to 64 MiB (`USER_WINDOW_BYTES` above). The KDF
// known-answer pair `tests window` uses: HOLOCRON.ELF `--kdf-selftest` derives Argon2id over these inputs IN
// RING 3 at Holocron's metal parameters (48 MiB, t 3, p 4 — the memory the window holds beside image, heap
// and stack) and the kernel recomputes the same key through SYS_KDF's body; the exit status carries 23 bits.
// =================================================================================================

/// WINDOW2: Holocron's metal ring parameters — Argon2id memory in KiB (48 MiB).
pub const WINDOW2_KDF_M_KIB: u32 = 48 * 1024;
/// WINDOW2: passes.
pub const WINDOW2_KDF_T: u32 = 3;
/// WINDOW2: lanes.
pub const WINDOW2_KDF_P: u32 = 4;
/// WINDOW2: the KAT password (not a secret).
pub const WINDOW2_KAT_PW: &[u8] = b"window2-kat";
/// WINDOW2: the KAT salt.
pub const WINDOW2_KAT_SALT: [u8; 16] = *b"UnaOS-WINDOW2-16";
/// WINDOW2: the heap a ring-3 program must be able to touch (`tests window` `alloc48m`).
pub const WINDOW2_ALLOC_BYTES: u64 = 48 << 20;
const _: () = assert!((WINDOW2_KDF_M_KIB as u64) * 1024 + (8 << 20) <= USER_WINDOW_BYTES);
const _: () = assert!(WINDOW2_ALLOC_BYTES + (8 << 20) <= USER_WINDOW_BYTES);

#[cfg(test)]
mod window2_tests {
    extern crate std;
    use super::*;
    #[test]
    fn window2_constants() {
        assert_eq!(USER_WINDOW_BYTES, 67_108_864);
        assert_eq!(USER_XWIN_OFF / (2 << 20) + USER_WINDOW_BYTES / (2 << 20), 33); // PD/L2 entries 1..=32
        let mut b = [0u8; KDF_HDR_LEN + KDF_PW_MAX + KDF_SALT_MAX];
        let n = kdf_request(WINDOW2_KDF_M_KIB, WINDOW2_KDF_T, WINDOW2_KDF_P, WINDOW2_KAT_PW, &WINDOW2_KAT_SALT, &mut b).unwrap();
        assert!(kdf_parse(&b[..n]).is_some(), "the KAT parameters are inside SYS_KDF's bounds");
        std::println!(":: WINDOW2-ABI: bytes={} kdf_m_kib={} alloc={} -> PASS ::", USER_WINDOW_BYTES, WINDOW2_KDF_M_KIB, WINDOW2_ALLOC_BYTES);
    }
}
// APPRES (rmbp-ledger B398, MACPARITY §16 B4 / row 38) — a program's RESOURCES: a second UnaOS note, type
// APP_RES_NOTE_TYPE, in a NON-ALLOC SHT_NOTE section `.note.unaos.res` with no program header (the loader maps
// PT_LOAD only and never sees it). `tools/una-res` writes it after the strip; the kernel's registrar
// (`fs/appres.rs`) reads it through the section table and caches it as attributes. Desc layout and keys:
// `midden_core::RES_MAGIC` and the `RES_KEY_*` constants (the parse lives there). Appended at the tail.
/// The resource note's section name.
pub const APP_RES_SECTION: &str = ".note.unaos.res";
/// The resource note's type (owner "UnaOS", like APP_NOTE_TYPE's).
pub const APP_RES_NOTE_TYPE: u32 = 2;

// =================================================================================================
// DIALOG2 (rmbp-ledger B404) — a ring-3 program raises its OWN alert, sheet or toast, and hears the answer.
// Appended at the file tail so no existing line moves.
// =================================================================================================

/// Bus verb: a free-standing alert owned by the caller (app-modal to the caller's windows). Body: [`dialog_body`].
pub const BUS_VERB_DIALOG: u8 = 20;
/// Bus verb: the same alert as a SHEET on the caller's front window.
pub const BUS_VERB_SHEET: u8 = 21;
/// Bus verb: a one-line toast titled with the caller's (kernel-stamped) name; buttons are ignored, no answer.
pub const BUS_VERB_TOAST: u8 = 22;
const _: () = assert!(BUS_VERB_DIALOG > BUS_VERB_PREF_CHANGED && BUS_VERB_TOAST < BUS_VERB_REGISTER);
/// The answer to a dialog/sheet, delivered to the POSTER's input ring (never to the focused slot). Payload
/// `[15:8]` = the caller's token, `[7:0]` = the button index (left to right; the default is the last).
pub const INPUT_EV_DIALOG_ANSWER: u64 = 11; // 10 is INPUT_EV_CLOSE_REQ (APPMENU2); renumbered at merge17
/// The field separator inside a dialog body (ASCII unit separator).
pub const DIALOG_SEP: u8 = 0x1F;
/// Buttons per dialog (the default is the rightmost — the last).
pub const DIALOG_BTN_MAX: usize = 3;

/// A parsed dialog request: `token` comes back in the answer; `info` may hold up to three `\n` lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogReq<'a> {
    pub token: u8,
    pub message: &'a [u8],
    pub info: &'a [u8],
    pub buttons: [&'a [u8]; DIALOG_BTN_MAX],
    pub nb: u8,
}

/// Encode: `[token][nb] message SEP info (SEP button){nb}`. `None` when a field holds the separator, there are
/// more than three buttons, or `out` is too small.
pub fn dialog_body(token: u8, message: &[u8], info: &[u8], buttons: &[&[u8]], out: &mut [u8]) -> Option<usize> {
    if buttons.len() > DIALOG_BTN_MAX || message.contains(&DIALOG_SEP) || info.contains(&DIALOG_SEP) || buttons.iter().any(|b| b.contains(&DIALOG_SEP)) {
        return None;
    }
    let need = 2 + message.len() + 1 + info.len() + buttons.iter().map(|b| b.len() + 1).sum::<usize>();
    if out.len() < need {
        return None;
    }
    out[0] = token;
    out[1] = buttons.len() as u8;
    let mut n = 2;
    let mut put = |s: &[u8], n: &mut usize| {
        out[*n..*n + s.len()].copy_from_slice(s);
        *n += s.len();
    };
    put(message, &mut n);
    put(&[DIALOG_SEP], &mut n);
    put(info, &mut n);
    for b in buttons {
        put(&[DIALOG_SEP], &mut n);
        put(b, &mut n);
    }
    Some(n)
}

/// Decode a [`dialog_body`] frame; refused whole (`None`) when the field count does not match `nb`.
pub fn dialog_parse(body: &[u8]) -> Option<DialogReq<'_>> {
    if body.len() < 2 || body[1] as usize > DIALOG_BTN_MAX {
        return None;
    }
    let (token, nb) = (body[0], body[1]);
    let mut it = body[2..].split(|&b| b == DIALOG_SEP);
    let message = it.next()?;
    let info = it.next()?;
    let mut buttons: [&[u8]; DIALOG_BTN_MAX] = [&[]; DIALOG_BTN_MAX];
    for slot in buttons.iter_mut().take(nb as usize) {
        *slot = it.next()?;
    }
    if it.next().is_some() {
        return None;
    }
    Some(DialogReq { token, message, info, buttons, nb })
}

/// The packed answer event a poster reads from its input ring.
pub const fn dialog_answer_pack(token: u8, button: u8) -> u64 {
    input_ev_pack(INPUT_EV_DIALOG_ANSWER, ((token as u64) << 8) | button as u64)
}

#[cfg(test)]
mod dialog2_tests {
    use super::*;
    #[test]
    fn dialog_body_round_trip() {
        let mut b = [0u8; 128];
        let n = dialog_body(7, b"Save changes?", b"Your changes will be lost.", &[b"Don't Save", b"Cancel", b"Save"], &mut b).unwrap();
        let r = dialog_parse(&b[..n]).unwrap();
        assert_eq!((r.token, r.nb, r.message, r.info), (7, 3, &b"Save changes?"[..], &b"Your changes will be lost."[..]));
        assert_eq!(r.buttons[2], b"Save");
        let n = dialog_body(1, b"hello", b"", &[], &mut b).unwrap();
        assert_eq!(dialog_parse(&b[..n]).unwrap().nb, 0);
        assert!(dialog_body(1, b"a\x1fb", b"", &[], &mut b).is_none());
        assert!(dialog_parse(&[1, 2, b'm', DIALOG_SEP, b'i', DIALOG_SEP, b'x']).is_none(), "two buttons declared, one sent");
        assert_eq!(dialog_answer_pack(7, 2) >> INPUT_EV_TYPE_SHIFT, INPUT_EV_DIALOG_ANSWER);
        assert_eq!(dialog_answer_pack(7, 2) & 0xFFFF, 0x0702);
    }
}

// =================================================================================================
// SETTINGSFILES (rmbp-ledger B407, R98): a program declares its own settings stanza (`app.<name>.*`,
// stored in `<home>/settings/<name>`). Body: `<name>` NUL then `<key>\t<spec>\t<default literal>\t<doc>`
// lines (prefs_core::declare). Kernel-fulfilled beside PREF_GET/SET/LIST; -EACCES outside the session,
// -EINVAL malformed. Appended at the file tail.
// =================================================================================================

/// Bus verb: declare a program's settings stanza.
pub const BUS_VERB_PREF_DECLARE: u8 = 23; // 20..=22 are DIALOG2's dialog/sheet/toast; renumbered at merge17
const _: () = assert!(BUS_VERB_PREF_DECLARE > BUS_VERB_TOAST && BUS_VERB_PREF_DECLARE < BUS_VERB_REGISTER);
// SMALLFIX3 (rmbp-ledger B416) — THE CODES ARE UNIQUE BY CONSTRUCTION. Three arcs of one wave each took the
// next free number from their own branch (event 10 twice, bus verb 20 twice): a clash only showed at the fold.
// Every input-ring event type and every kernel bus verb is listed here and a duplicate fails the BUILD on both
// arches and the host. An arc minting a code appends its constant to the list (tail-neutral); the kernel's
// `tests smallfix3` prints `event_codes=unique bus_verbs=unique` from the same lists.
/// Every input-ring event type (`INPUT_EV_*` the ring carries).
pub const INPUT_EV_ALL: &[u64] = &[
    INPUT_EV_KEY_DOWN, INPUT_EV_KEY_UP, INPUT_EV_MOUSE_REL, INPUT_EV_MOUSE_ABS, INPUT_EV_BUTTON, INPUT_EV_WHEEL,
    INPUT_EV_ACTION, INPUT_EV_MENU_PICK, INPUT_EV_WIN_RESIZE, INPUT_EV_CLOSE_REQ, INPUT_EV_DIALOG_ANSWER, INPUT_EV_DROP, INPUT_EV_CHAR, INPUT_EV_SCROLL, // RING3SCROLL (B778): INPUT_EV_SCROLL appended before this comment. KEYCHARS (B718): appended on the list's last line
];
/// Every kernel bus verb tag (the registrable range `>= BUS_VERB_FULFIL_MIN` is the bus's, not listed). The
/// HOLOCRON band is listed by its two ends; [`codes_unique_u8`] also refuses any other tag inside the band.
pub const BUS_VERB_ALL: &[u8] = &[
    BUS_VERB_LS, BUS_VERB_CAT, BUS_VERB_CP, BUS_VERB_WRITE, BUS_VERB_RM, BUS_VERB_MV, BUS_VERB_MENU_PUBLISH,
    BUS_VERB_MENU_CLEAR, BUS_VERB_MENU_GET, BUS_VERB_NOTICE, BUS_VERB_ATTR_SET, BUS_VERB_ATTR_GET, BUS_VERB_ATTR_LIST,
    BUS_VERB_ATTR_QUERY, BUS_VERB_ATTR_STAT, BUS_VERB_PREF_GET, BUS_VERB_PREF_SET, BUS_VERB_PREF_LIST,
    BUS_VERB_PREF_CHANGED, BUS_VERB_REGISTER, BUS_VERB_HOLOCRON_FIRST, BUS_VERB_HOLOCRON_LAST, BUS_VERB_DIALOG,
    BUS_VERB_SHEET, BUS_VERB_TOAST, BUS_VERB_PREF_DECLARE, BUS_VERB_DROP_GET, BUS_VERB_A11Y_TREE, BUS_VERB_SCROLL_SET, BUS_VERB_PREF_UNSET, // PREFS-UNSET-BUS (rmbp-ledger B1166): verb 29 appended. RING3SCROLL (B778): verb 28 appended on the last line
];
/// No two entries equal (and none zero). `const` so the assertion below runs in the compiler.
pub const fn codes_unique_u64(v: &[u64]) -> bool {
    let mut i = 0;
    while i < v.len() {
        if v[i] == 0 {
            return false;
        }
        let mut j = i + 1;
        while j < v.len() {
            if v[i] == v[j] {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}
/// The bus-verb form: unique, non-zero, below the registrable range, and nothing but the band's own two ends
/// inside the HOLOCRON band.
pub const fn codes_unique_u8(v: &[u8]) -> bool {
    let mut i = 0;
    while i < v.len() {
        let x = v[i];
        let in_band = x >= BUS_VERB_HOLOCRON_FIRST && x <= BUS_VERB_HOLOCRON_LAST;
        let band_end = x == BUS_VERB_HOLOCRON_FIRST || x == BUS_VERB_HOLOCRON_LAST;
        if x == 0 || (x >= BUS_VERB_FULFIL_MIN && !in_band) || (in_band && !band_end) {
            return false;
        }
        let mut j = i + 1;
        while j < v.len() {
            if x == v[j] {
                return false;
            }
            j += 1;
        }
        i += 1;
    }
    true
}
const _: () = assert!(codes_unique_u64(INPUT_EV_ALL), "SMALLFIX3: two INPUT_EV_* event types share a code");
const _: () = assert!(codes_unique_u8(BUS_VERB_ALL), "SMALLFIX3: two BUS_VERB_* verbs share a tag");

// SECREVIEW (B442): a bounded host fuzz of every ring-3-facing body parser in this crate — fixed seeds, no
// dependency, a fixed iteration count. A panic on ring-3 bytes is a finding; the round-trips pin the encoders.
#[cfg(test)]
mod secreview_fuzz {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        /// A body biased toward the parsers' structure bytes (separators, small lengths, zeros, high bits).
        fn body(&mut self, max: usize) -> Vec<u8> {
            let n = (self.next() as usize) % (max + 1);
            (0..n).map(|_| match self.next() % 8 { 0 => DIALOG_SEP, 1 => 0, 2 => (self.next() % 8) as u8, 3 => 0xFF, _ => self.next() as u8 }).collect()
        }
    }

    #[test]
    fn parsers_never_panic_on_ring3_bytes() {
        for seed in [1u64, 0x9E37_79B9_7F4A_7C15, 0xDEAD_BEEF, 42, 7_777_777] {
            let mut r = Rng(seed);
            for _ in 0..20_000 {
                let b = r.body(BUS_BODY_MAX + 64);
                if let Some(d) = dialog_parse(&b) {
                    assert!(d.nb as usize <= DIALOG_BTN_MAX);
                }
                if let Ok((p, k, rest)) = attr_req_parse(&b) {
                    assert!(p.len() <= ATTR_PATH_MAX && k.len() <= ATTR_KEY_MAX && p.len() + k.len() + rest.len() + ATTR_REQ_HDR_LEN == b.len());
                }
                if let Ok((_, p, used)) = attr_wire_parse(&b) {
                    assert!(used <= b.len() && p.len() + ATTR_WIRE_HDR_LEN == used);
                }
                let _ = whoami_parse(&b);
                let _ = kdf_parse(&b);
                let _ = MenuWireItem::from_bytes(&b);
                if b.len() >= MENU_ITEM_LEN {
                    let _ = MenuWireItem::from_bytes(&b[..MENU_ITEM_LEN]);
                }
            }
        }
    }

    #[test]
    fn dialog_round_trip_under_fuzz() {
        let mut r = Rng(0x5EC_2026);
        let mut out = [0u8; 512];
        for _ in 0..20_000 {
            let (m, i) = (r.body(60), r.body(60));
            let nb = (r.next() % 4) as usize;
            let bs: Vec<Vec<u8>> = (0..nb).map(|_| r.body(12)).collect();
            let br: Vec<&[u8]> = bs.iter().map(|v| v.as_slice()).collect();
            if let Some(n) = dialog_body(r.next() as u8, &m, &i, &br, &mut out) {
                let d = dialog_parse(&out[..n]).expect("an encoded dialog parses");
                assert!(d.message == &m[..] && d.info == &i[..] && d.nb as usize == nb);
            }
        }
    }
}

// ATTRKEYS (B452, ARCH-2026-10-06 F9, R79) — THE attribute-key registry, one home for both rings. Every
// attribute name the kernel, a shared core or a ring-3 handler reads or writes is declared HERE and nowhere
// else; the old homes (fs/filetype, fs/assoc, fs/attrfacts, fs/appres, midden_core RES_KEY_*, vein's vault)
// alias these constants. The spellings are ON-DISK FORMAT (UnaFS attributes on flown cards): never respell
// one in place. GATE-ATTRKEYS (`scripts/attrkeys-check.py`) refuses a key-shaped literal outside this file.
pub mod attr_keys {
    // ---- una: — the system's own keys
    /// A file's MIME type (FILETYPE).
    pub const TYPE: &str = "una:type";
    /// On a type object: the opener program (ASSOC).
    pub const OPENER: &str = "una:opener";
    /// On a type object: its icon; also the prefix of the resource block's rendered icons.
    pub const ICON: &str = "una:icon";
    /// A display name: a type object's (ASSOC) and an app resource block's (APPRES).
    pub const NAME: &str = "una:name";
    /// On a FILE: the program it prefers over its type's opener (ASSOC).
    pub const PREFERRED: &str = "una:preferred";
    /// The mtime the sniffed facts were taken at (ATTRCOLUMNS).
    pub const FACTS_MTIME: &str = "una:facts-mtime";
    /// Per-key change times (ATTRCOLUMNS).
    pub const ATTRTIMES: &str = "una:attrtimes";
    /// A folder's chosen attribute columns, comma-separated (ATTRCOLUMNS).
    pub const VIEW: &str = "una:view";
    /// APPRES cache: the program path a type object's icon came from.
    pub const APP_PATH: &str = "una:app.path";
    /// APPRES cache: that program's stamp.
    pub const APP_STAMP: &str = "una:app.stamp";
    /// On a type object: the programs that declare they open it (newline-separated).
    pub const APPS: &str = "una:apps";
    /// APPRES resource block: the app's signature, reverse-DNS.
    pub const SIGNATURE: &str = "una:signature";
    /// APPRES resource block: `semver+build`.
    pub const VERSION: &str = "una:version";
    /// APPRES resource block: `windowed` · `resident` · `console`.
    pub const KIND: &str = "una:kind";
    /// APPRES resource block: the icon's SVG source.
    pub const ICON_SVG: &str = "una:icon.svg";
    /// APPRES resource block: the icon at 32, 64, 128 px (RGBA PNG).
    pub const ICON_32: &str = "una:icon.32";
    pub const ICON_64: &str = "una:icon.64";
    pub const ICON_128: &str = "una:icon.128";
    /// APPRES resource block: the MIME types the app opens, newline-separated.
    pub const DOCTYPES: &str = "una:doctypes";
    /// DROPTYPES (B477): APPRES resource block — the MIME types a program's windows take as a drop,
    /// newline-separated (`type/*` and `*/*` allowed; absent = takes nothing).
    pub const DROPTYPES: &str = "una:droptypes";
    /// TRASHTIME (B308): the original absolute path (String).
    pub const TRASH_ORIGIN: &str = "una:trash-origin";
    /// TRASHTIME: when it was trashed, unix seconds (Int).
    pub const TRASH_TIME: &str = "una:trash-time";
    /// TRASHTIME: the session user who trashed it (String).
    pub const TRASH_BY: &str = "una:trash-by";
    /// EMBED (B317): the model that made a memory's vector (`<provider>/<model>`).
    pub const EMBED_MODEL: &str = "una:embed-model";
    /// EMBED: that vector's width.
    pub const EMBED_DIMS: &str = "una:embed-dims";
    // ---- media: / doc: / image: — the sniffed facts (ATTRCOLUMNS)
    pub const MEDIA_WIDTH: &str = "media:width";
    pub const MEDIA_HEIGHT: &str = "media:height";
    pub const MEDIA_DURATION_MS: &str = "media:duration_ms";
    pub const MEDIA_CODEC: &str = "media:codec";
    pub const DOC_TITLE: &str = "doc:title";
    pub const IMAGE_ANIMATED: &str = "image:animated";
    // ---- bt. — a Bluetooth bond's record (BTHID). Un-namespaced spelling kept: it is on the flown cards.
    pub const BT_LINKKEY: &str = "bt.linkkey";
    pub const BT_KEYTYPE: &str = "bt.keytype";
    pub const BT_CLASS: &str = "bt.class";
    pub const BT_NAME: &str = "bt.name";
    pub const BT_HIDDESC: &str = "bt.hiddesc";
    // ---- job: — the jobs volume's records (UNAOSVOLUME, `jobs_core` K_*; it aliases these at the fold)
    pub const JOB_KIND: &str = "job:kind";
    pub const JOB_ID: &str = "job:id";
    pub const JOB_SEQ: &str = "job:seq";
    pub const JOB_STATUS: &str = "job:status";
    pub const JOB_FLIGHT: &str = "job:flight";
    pub const JOB_LINE: &str = "job:line";
    pub const JOB_SET_BY: &str = "job:set_by";
    pub const JOB_REFS: &str = "job:refs";
    pub const JOB_OWNER: &str = "job:owner";
    pub const JOB_ARC: &str = "job:arc";
    pub const JOB_TRACK: &str = "job:track";
    /// JOBSNEXT (B506): the executor's branch a `mica jobs cut` names, and the tip a `mica jobs land` records.
    pub const JOB_BRANCH: &str = "job:branch";
    pub const JOB_TIP: &str = "job:tip";

    /// FILETYPES (B423): a type object's description and its user-added extensions (merge19).
    pub const DESCRIPTION: &str = "una:description";
    pub const EXTENSIONS: &str = "una:extensions";
    /// RAWCORE (B444): a photograph's EXIF facts (merge19).
    pub const MEDIA_CAMERA: &str = "media:camera";
    pub const MEDIA_LENS: &str = "media:lens";
    pub const MEDIA_EXPOSURE: &str = "media:exposure";
    pub const MEDIA_ISO: &str = "media:iso";
    pub const MEDIA_FOCAL_MM: &str = "media:focal_mm";
    pub const MEDIA_TAKEN: &str = "media:taken";
    /// NAMEINDEX (B432): the one-name-per-directory index (merge19; `unafs::nameindex` mirrors these).
    pub const FSNAME: &str = "una:fsname";
    pub const FSNAME_INDEX: &str = "una:fsname-index";
    /// FOLDERVIEW (B424): a folder's remembered view (merge19).
    pub const VIEW_MODE: &str = "una:view.mode";
    pub const VIEW_COLUMNS: &str = "una:view.columns";
    pub const VIEW_SORT: &str = "una:view.sort";
    pub const VIEW_FRAME: &str = "una:view.frame";
    /// ASSOCSTAMP (B460): the FILETYPES registry directory's generation stamp (merge19).
    pub const FILETYPES_STAMP: &str = "una:filetypes.stamp";
    /// The namespaces a key may live in.
    pub const NAMESPACES: &[&str] = &["una:", "media:", "doc:", "image:", "bt.", "job:"];
    /// Every registered key, once.
    pub const ALL: &[&str] = &[
        TYPE, OPENER, ICON, NAME, PREFERRED, FACTS_MTIME, ATTRTIMES, VIEW, APP_PATH, APP_STAMP, APPS, SIGNATURE,
        VERSION, KIND, ICON_SVG, ICON_32, ICON_64, ICON_128, DOCTYPES, TRASH_ORIGIN, TRASH_TIME, TRASH_BY,
        EMBED_MODEL, EMBED_DIMS, MEDIA_WIDTH, MEDIA_HEIGHT, MEDIA_DURATION_MS, MEDIA_CODEC, DOC_TITLE,
        IMAGE_ANIMATED, BT_LINKKEY, BT_KEYTYPE, BT_CLASS, BT_NAME, BT_HIDDESC, JOB_KIND, JOB_ID, JOB_SEQ,
        JOB_STATUS, JOB_FLIGHT, JOB_LINE, JOB_SET_BY, JOB_REFS, JOB_OWNER, JOB_ARC, JOB_TRACK,
        JOB_BRANCH, JOB_TIP,
        DESCRIPTION, EXTENSIONS, MEDIA_CAMERA, MEDIA_LENS, MEDIA_EXPOSURE, MEDIA_ISO, MEDIA_FOCAL_MM, MEDIA_TAKEN, FSNAME, FSNAME_INDEX, VIEW_MODE, VIEW_COLUMNS, VIEW_SORT, VIEW_FRAME, FILETYPES_STAMP, DROPTYPES,
    ];

    const fn str_eq(a: &str, b: &str) -> bool {
        let (a, b) = (a.as_bytes(), b.as_bytes());
        if a.len() != b.len() {
            return false;
        }
        let mut i = 0;
        while i < a.len() {
            if a[i] != b[i] {
                return false;
            }
            i += 1;
        }
        true
    }
    const fn has_prefix(s: &str, p: &str) -> bool {
        let (s, p) = (s.as_bytes(), p.as_bytes());
        if s.len() <= p.len() {
            return false;
        }
        let mut i = 0;
        while i < p.len() {
            if s[i] != p[i] {
                return false;
            }
            i += 1;
        }
        true
    }
    /// No two keys share a spelling, and every key sits in a registered namespace.
    pub const fn registry_sound(v: &[&str]) -> bool {
        let mut i = 0;
        while i < v.len() {
            let mut ns = false;
            let mut n = 0;
            while n < NAMESPACES.len() {
                if has_prefix(v[i], NAMESPACES[n]) {
                    ns = true;
                }
                n += 1;
            }
            if !ns {
                return false;
            }
            let mut j = i + 1;
            while j < v.len() {
                if str_eq(v[i], v[j]) {
                    return false;
                }
                j += 1;
            }
            i += 1;
        }
        true
    }
    const _: () = assert!(registry_sound(ALL), "ATTRKEYS: two attribute keys share a name, or one has no namespace");

    #[cfg(test)]
    mod tests {
        extern crate std;
        use super::*;
        #[test]
        fn attrkeys_registry_has_no_duplicates() {
            for (i, a) in ALL.iter().enumerate() {
                assert!(NAMESPACES.iter().any(|p| a.starts_with(p) && a.len() > p.len()), "{a}: no namespace");
                for b in &ALL[i + 1..] {
                    assert_ne!(a, b, "ATTRKEYS: {a} registered twice");
                }
            }
            assert!(!registry_sound(&[TYPE, TYPE]), "the const control must refuse a duplicate");
            assert!(!registry_sound(&["nospace"]), "the const control must refuse a bare name");
            assert!(crate::TRASH_QUERY.starts_with(TRASH_ORIGIN));
            std::println!(":: ATTRKEYS: keys={} unique namespaces={} -> PASS ::", ALL.len(), NAMESPACES.len());
        }
    }
}
// =================================================================================================
// RINGLOGIN (rmbp-ledger B465) — SYS_RINGKEY, the login's door to Holocron's ring. TAIL-APPENDED.
//
// The login (kernel `users::login`, the one path holding a verified password) derives the ring key ONCE
// (SYS_KDF's body, Argon2id) and posts it in a take-once slot; the password is never kept. HOLOCRON.ELF —
// only the process registered as Holocron's bus fulfiller, running as the door's user — takes it here:
//
//   `SYS_RINGKEY(RINGKEY_OP_TAKE, buf, RINGKEY_LEN)` -> `RINGKEY_NONE` (0, nothing posted),
//       `RINGKEY_KEY` (1, `buf` holds the door below; the kernel's copy is wiped), `RINGKEY_LOCK` (2, lock now),
//       or `-EACCES` (not Holocron's fulfiller / not the door's user), `-EINVAL`, `-EFAULT`.
//   `SYS_RINGKEY(RINGKEY_OP_REPORT, status, mode)` -> 0: Holocron's answer to the door (a holocron_core
//       wire status, 0 = OK) and the mode it applied (`RINGKEY_MODE_*`, or `RINGKEY_MODE_LOCKED` after a lock).
//
// Door layout (RINGKEY_LEN = 104): [0] mode (1 create, 2 open, 4 rekey) · [1..4] zero · [4..8] m_kib LE · [8..12]
// t LE · [12..16] p LE · [16..32] salt · [32..64] the ring key · [64..72] the login's ms clock at the submit (LE) ·
// [72..104] RINGLOGIN2 (B479): the OLD ring key of a REKEY (a password change; zero otherwise).
// Both arches under the kernel feature `lumen` (RINGLOGIN2 added the aarch64 arm); elsewhere the unknown-syscall default.
// =================================================================================================

/// `SYS_RINGKEY(op, a1, a2)` — see the block above.
pub const SYS_RINGKEY: u64 = 67; // after HOLOCRON2's SYS_KDF (66)
/// Take the door.
pub const RINGKEY_OP_TAKE: u64 = 0;
/// Report Holocron's answer.
pub const RINGKEY_OP_REPORT: u64 = 1;
/// Nothing posted.
pub const RINGKEY_NONE: i64 = 0;
/// A key was handed over.
pub const RINGKEY_KEY: i64 = 1;
/// Lock the ring now (the lock screen).
pub const RINGKEY_LOCK: i64 = 2;
/// Door mode: no ring yet — create it at the door's salt and parameters.
pub const RINGKEY_MODE_CREATE: u8 = 1;
/// Door mode: open the existing ring.
pub const RINGKEY_MODE_OPEN: u8 = 2;
/// Report mode: the ring was locked on a `RINGKEY_LOCK`.
pub const RINGKEY_MODE_LOCKED: u8 = 3;
/// RINGLOGIN2 (B479): door mode — a password change: re-wrap the ring from `old_key` to `key` (both derived at the
/// ring's own salt and parameters, which are kept).
pub const RINGKEY_MODE_REKEY: u8 = 4;
/// Door bytes.
pub const RINGKEY_LEN: usize = 104;
const _: () = assert!(SYS_RINGKEY == SYS_KDF + 1);

/// A decoded door.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RingDoor {
    /// `RINGKEY_MODE_CREATE` or `RINGKEY_MODE_OPEN`.
    pub mode: u8,
    /// Argon2id memory (KiB), passes, lanes.
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
    /// The ring salt.
    pub salt: [u8; 16],
    /// The ring key (the KDF's output — never the password).
    pub key: [u8; 32],
    /// The login's ms clock when the submit derived it.
    pub t0_ms: u64,
    /// RINGLOGIN2: a REKEY's old ring key (zero for create / open).
    pub old_key: [u8; 32],
}

/// Encode `d` into `out`.
pub fn ringdoor_encode(d: &RingDoor, out: &mut [u8; RINGKEY_LEN]) {
    out.fill(0);
    out[0] = d.mode;
    out[4..8].copy_from_slice(&d.m_kib.to_le_bytes());
    out[8..12].copy_from_slice(&d.t.to_le_bytes());
    out[12..16].copy_from_slice(&d.p.to_le_bytes());
    out[16..32].copy_from_slice(&d.salt);
    out[32..64].copy_from_slice(&d.key);
    out[64..72].copy_from_slice(&d.t0_ms.to_le_bytes());
    out[72..104].copy_from_slice(&d.old_key);
}

/// Decode a door; `None` for an unknown mode or a nonzero reserved byte.
pub fn ringdoor_parse(b: &[u8; RINGKEY_LEN]) -> Option<RingDoor> {
    if !(b[0] == RINGKEY_MODE_CREATE || b[0] == RINGKEY_MODE_OPEN || b[0] == RINGKEY_MODE_REKEY) || b[1..4] != [0, 0, 0] {
        return None;
    }
    let u = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&b[16..32]);
    let mut key = [0u8; 32];
    key.copy_from_slice(&b[32..64]);
    let mut t0 = [0u8; 8];
    t0.copy_from_slice(&b[64..72]);
    let mut old_key = [0u8; 32];
    old_key.copy_from_slice(&b[72..104]);
    Some(RingDoor { mode: b[0], m_kib: u(4), t: u(8), p: u(12), salt, key, t0_ms: u64::from_le_bytes(t0), old_key })
}

#[cfg(test)]
mod ringlogin_tests {
    use super::*;
    #[test]
    fn ringdoor_round_trip() {
        let d = RingDoor { mode: RINGKEY_MODE_OPEN, m_kib: WINDOW2_KDF_M_KIB, t: WINDOW2_KDF_T, p: WINDOW2_KDF_P, salt: [3; 16], key: [9; 32], t0_ms: 12345, old_key: [0; 32] };
        let mut b = [0u8; RINGKEY_LEN];
        ringdoor_encode(&d, &mut b);
        assert_eq!(ringdoor_parse(&b), Some(d));
        let r = RingDoor { mode: RINGKEY_MODE_REKEY, old_key: [5; 32], ..d };
        ringdoor_encode(&r, &mut b);
        assert_eq!(ringdoor_parse(&b), Some(r));
        b[0] = 7;
        assert_eq!(ringdoor_parse(&b), None);
    }
}
// =================================================================================================
// DRAGDROP2 (rmbp-ledger B470, MACPARITY row 18) — THE RING-3 DROP PROTOCOL. A drop on a ring-3 program's
// window: the kernel holds the dropped paths for that program under a token and pushes `INPUT_EV_DROP` to its
// input ring; the program asks `BUS_VERB_DROP_GET` (body `[token]`) and the reply body is the paths,
// newline-joined. One parse ([`drop_paths`]) both rings link. Appended at the tail so no existing line moves.
// =================================================================================================

/// A drop landed on one of the receiver's windows. Payload `[15:8]` = the token to ask for, `[7:0]` = the count
/// of paths (saturating at 255).
pub const INPUT_EV_DROP: u64 = 12; // 11 is INPUT_EV_DIALOG_ANSWER; SMALLFIX4 (B466) mints none
/// Bus verb: fetch a drop's paths. Request body `[token]`; reply body the paths, `\n`-joined (`-ENOENT` = no
/// such drop for this caller: it was taken, or it never was).
pub const BUS_VERB_DROP_GET: u8 = 24; // 23 is BUS_VERB_PREF_DECLARE
const _: () = assert!(BUS_VERB_DROP_GET > BUS_VERB_PREF_DECLARE && BUS_VERB_DROP_GET < BUS_VERB_REGISTER);
/// Paths one drop carries at most (the reply must fit one bus body).
pub const DROP_PATHS_MAX: usize = 32;

/// The `INPUT_EV_DROP` payload for `token` and `n` paths.
pub const fn drop_ev_payload(token: u8, n: usize) -> u64 {
    ((token as u64) << 8) | (if n > 255 { 255 } else { n as u64 })
}

/// `(token, count)` from an `INPUT_EV_DROP` payload.
pub const fn drop_ev_parse(payload: u64) -> (u8, u8) {
    ((payload >> 8) as u8, payload as u8)
}

/// Encode `paths` as a DROP_GET reply body into `out` (`\n`-joined). `None` when a path is empty or holds a
/// newline or a NUL, there are more than [`DROP_PATHS_MAX`], or `out` is too small.
pub fn drop_body(paths: &[&[u8]], out: &mut [u8]) -> Option<usize> {
    if paths.len() > DROP_PATHS_MAX {
        return None;
    }
    let mut n = 0usize;
    for (i, p) in paths.iter().enumerate() {
        if p.is_empty() || p.contains(&b'\n') || p.contains(&0) {
            return None;
        }
        let need = p.len() + (i > 0) as usize;
        if n + need > out.len() {
            return None;
        }
        if i > 0 {
            out[n] = b'\n';
            n += 1;
        }
        out[n..n + p.len()].copy_from_slice(p);
        n += p.len();
    }
    Some(n)
}

/// The paths of a DROP_GET reply body, in order (empty lines skipped; at most [`DROP_PATHS_MAX`]).
pub fn drop_paths(body: &[u8]) -> impl Iterator<Item = &[u8]> {
    body.split(|&c| c == b'\n').filter(|l| !l.is_empty()).take(DROP_PATHS_MAX)
}

#[cfg(test)]
mod dragdrop2_tests {
    use super::*;
    #[test]
    fn drop_body_round_trip() {
        let mut out = [0u8; 64];
        let n = drop_body(&[b"/home/u/a.txt", b"/home/u/B"], &mut out).unwrap();
        let v: [&[u8]; 2] = [b"/home/u/a.txt", b"/home/u/B"];
        assert!(drop_paths(&out[..n]).eq(v.iter().copied()));
        assert!(drop_body(&[b"a\nb"], &mut out).is_none());
        assert!(drop_body(&[b""], &mut out).is_none());
        assert_eq!(drop_ev_parse(drop_ev_payload(7, 3)), (7, 3));
        assert_eq!(drop_ev_parse(drop_ev_payload(1, 999)), (1, 255));
    }
}

// =================================================================================================
// HOLOCRONARM (rmbp-ledger B484) — the Argon2id parameters a NEW ring is made at, per arch. x86: WINDOW2's
// (48 MiB, t 3, p 4 — unchanged). aarch64: the kernel heap is 48 MiB (`allocator::HEAP_SIZE`) and both the
// login's kernel KDF and the ring-3 window's frames come from it, so 48 MiB could never be lent there; the
// ring is made at holocron_core's FLOOR memory (19 MiB, OWASP's minimum) with WINDOW2's t and p. An OPEN
// always derives at the ring header's own parameters, so a ring made on either arch opens on both.
// `keyring::ring_login` (create) and HOLOCRON.ELF's `METAL_KDF` read these. Design:
// docs/dev/evidence/rmbp-1005/holocronarm.md.
// =================================================================================================

/// HOLOCRONARM: Argon2id memory in KiB for a new ring on this arch.
#[cfg(not(target_arch = "aarch64"))]
pub const RING_KDF_M_KIB: u32 = WINDOW2_KDF_M_KIB;
/// HOLOCRONARM: Argon2id memory in KiB for a new ring on this arch (19 MiB: the 48 MiB heap's share).
#[cfg(target_arch = "aarch64")]
pub const RING_KDF_M_KIB: u32 = 19 * 1024;
/// HOLOCRONARM: passes for a new ring.
pub const RING_KDF_T: u32 = WINDOW2_KDF_T;
/// HOLOCRONARM: lanes for a new ring.
pub const RING_KDF_P: u32 = WINDOW2_KDF_P;
const _: () = assert!(RING_KDF_M_KIB <= WINDOW2_KDF_M_KIB && RING_KDF_M_KIB >= 19 * 1024 && RING_KDF_M_KIB >= 8 * RING_KDF_P);

// =================================================================================================
// RING3EXEC (rmbp-ledger B521) — spawn by PATH for ring 3. `SYS_SPAWN` (8) instantiates only the fixed staged
// HELLO.BIN; a ring-3 shell (MIDDEN.ELF) needs `run <path>` and bare names. The kernel resolves the path in the
// live namespace, reads the image AS THE CALLER (the VFS ACL: owner/grants, ROOTACL's `system` reads for
// everyone), applies the shell's `run`/bare-name pre-checks (regular file, non-empty, within the user image cap,
// short read, ELF64 magic/class/data/e_machine), APPTRUST's direct-launch door (a program off the system volume
// is launched only once the user said Open this session), and spawns it DETACHED — the `bg` body — under the
// CALLER's principal (an anonymous caller's child is anonymous). Both arches: aarch64 serves it since ARMPIPE (A108).
// Appended at the file tail so no existing line moves. Design: docs/dev/OS/02_KERNEL_CORE/userspace.md §RING3EXEC.
//
//   `SYS_SPAWN_PATH(path_ptr, path_len, argv_ptr, argc)` -> the child's pid (> 0) or -errno.
//     path    absolute, 2..=PATH_IO_PATH_MAX bytes of UTF-8, no empty / `.` / `..` component.
//     argv    `argc` (0..=ARGS_MAX) descriptors of [`SpawnArg`] (`[ptr u64][len u64]`, each string
//             1..=SPAWN_ARG_MAX bytes of UTF-8); argc 0 = argv `[path]`. argv[0] is the word that named it.
//     errors  -EINVAL (bad path/argv shape), -EFAULT (a pointer outside the caller's window), -ENOENT,
//             -EISDIR, -EACCES (the ACL refused the read, or APPTRUST did not grant the launch), -E2BIG
//             (image over the cap / argv over the args page), -ENOEXEC (not an ELF64 image for this arch),
//             -EIO (short read), -EAGAIN (the loader refused: process table, slots, memory's limit).
// =================================================================================================

/// `SYS_SPAWN_PATH(path_ptr, path_len, argv_ptr, argc)` — see the block above.
pub const SYS_SPAWN_PATH: u64 = 68; // after RINGLOGIN's SYS_RINGKEY (67)
/// One argv descriptor in the caller's memory.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SpawnArg {
    pub ptr: u64,
    pub len: u64,
}
/// Bytes of one argv string at most.
pub const SPAWN_ARG_MAX: usize = 255;
/// Argument list too long / image over the cap.
pub const E2BIG: i64 = -7;
/// Not an executable image for this arch.
pub const ENOEXEC: i64 = -8;
const _: () = assert!(SYS_SPAWN_PATH == SYS_RINGKEY + 1 && core::mem::size_of::<SpawnArg>() == 16);

// =================================================================================================
// CURSORSHAPE (rmbp-ledger B550; R108 — the pane contract's INPUT half: a surface in, an input stream out, a
// resize, and now the POINTER SHAPE the pane asks for over its own content). AETHERPTR (B543) made the system
// sprite the ONE pointer on the glass and left the hand over a link ABSENT, because no verb let a program ask the
// compositor for a shape. This is that verb.
//
//   SYS_CURSOR_SHAPE(shape) -> 0 / -EINVAL
//     shape   one of the CURSOR_* values below (a u64 enum; anything >= CURSOR_SHAPES is -EINVAL).
//     effect  the shape is stored on the CALLER's slot (x86: the process slot; aarch64: the ASID) and, when the
//             caller holds input focus, published to the compositor's sprite, which draws it at the next sprite
//             paint (a pointer report or a composite tail — the change arms the sprite's owed repaint). The
//             request of a program WITHOUT focus is stored and never shown: only the focused program receives
//             the pointer (INPUT_EV_MOUSE_ABS), so only it can know what is under it.
//     focus   a focus change resets the program LOSING focus to CURSOR_ARROW and shows the shape the program
//             GAINING it has stored (CURSOR_ARROW for the shell); a slot torn down is reset to CURSOR_ARROW,
//             so a reused slot inherits nothing. The kernel side is `user_input_set_active` on both arches.
//     hotspot each shape's click point is its own (the beam's centre, the hand's fingertip): the sprite is drawn
//             offset so its hotspot sits on the pointer, and the pointer position INPUT_EV_MOUSE_ABS carries is
//             unchanged by the shape — a program hit-tests exactly as before.
//     cost    the kernel compares against the shown shape, so calling it on EVERY pointer event is the intended
//             use (no ring-3 cache to go stale across a focus change).
//
// Numbered 69: the next free number after RING3EXEC's SYS_SPAWN_PATH (68), continuing the tail-append order the
// verbs since 63 follow (each `= n; // after <prev>`). 34..=39 are unassigned too and are left alone: nothing here
// needs to sit beside the window verbs, and a gap is cheaper to keep than to explain. Free on both arches at the
// arc's base abcb8d33: no `SYS_*: u64 = 69` anywhere in the tree, and neither dispatcher matches a literal 69.
// =================================================================================================

/// `SYS_CURSOR_SHAPE(shape)` — see the block above.
pub const SYS_CURSOR_SHAPE: u64 = 69; // after RING3EXEC's SYS_SPAWN_PATH (68)
/// The system arrow — the default, and what every focus change and teardown resets to.
pub const CURSOR_ARROW: u64 = 0;
/// A pointing hand — over a link or anything that navigates on a click.
pub const CURSOR_HAND: u64 = 1;
/// The text beam — over selectable or editable text.
pub const CURSOR_TEXT: u64 = 2;
/// A crosshair — a precise point or a region selection.
pub const CURSOR_CROSSHAIR: u64 = 3;
/// Four-way move — something under the pointer can be dragged anywhere.
pub const CURSOR_MOVE: u64 = 4;
/// Vertical resize — a horizontal edge or splitter that drags up/down.
pub const CURSOR_RESIZE_NS: u64 = 5;
/// Horizontal resize — a vertical edge or splitter that drags left/right.
pub const CURSOR_RESIZE_EW: u64 = 6;
/// Busy — the program is working and will not answer the pointer yet.
pub const CURSOR_BUSY: u64 = 7;
/// One past the last shape: the table width, and the first value `SYS_CURSOR_SHAPE` refuses.
pub const CURSOR_SHAPES: u64 = 8;
const _: () = assert!(SYS_CURSOR_SHAPE == SYS_SPAWN_PATH + 1 && CURSOR_BUSY + 1 == CURSOR_SHAPES);

// =================================================================================================
// PREFCHANGED (rmbp-ledger B558; B337 SETTINGSBUS the parent) — PrefChanged (verb 19) DELIVERED to ring 3.
//
//   subscribe  SYS_MSEND of a v1 REQUEST, verb `BUS_VERB_PREF_CHANGED`, body = a key-address PREFIX: UTF-8, no NUL,
//              at most `PREF_SUB_PREFIX_MAX` bytes, matched against the changed key's `<ns>.<key>` with
//              `starts_with` (`system.appearance.` = the appearance keys; empty = every key). Reply: status 0,
//              empty body. -EINVAL a bad body (or the shared/kernel row); -ENOSPC past `PREF_SUB_MAX` prefixes
//              for this owner. The same prefix twice is one subscription (idempotent).
//   delivery   on every accepted write whose address matches one of the owner's prefixes, ONE frame per write
//              into the owner's mailbox: kind REPLY, verb 19, corr 0, status 0, the kernel reply principal,
//              body `<ns>.<key>` NUL `<literal>` [NUL `clamped=true`] (prefs_core::wire, the kernel's own frame of
//              record). The mailbox stays bounded by its depth; a frame that does not fit (one slot is kept for
//              the owner's own replies) is dropped and counted, said once on the wire.
//   teardown   the subscription dies with the address space (x86 slot / aarch64 ASID teardown); a frame raced
//              past it carries the dead tenant's generation and is discarded by MRECV.
//   waiting    `SYS_MRECV(buf, len, MRECV_NOWAIT)` answers -EAGAIN on an empty mailbox instead of parking, so a
//              frame loop drains its PrefChanged frames beside its input ring. Any other third argument blocks,
//              exactly as before (the value is a magic word, not a bit, so a caller leaving garbage in the third
//              register never turns non-blocking by accident).
// =================================================================================================

/// A PrefChanged subscription prefix's byte ceiling.
pub const PREF_SUB_PREFIX_MAX: usize = 64;
/// Prefixes one owner may hold (a program subscribes once per namespace it repaints from).
pub const PREF_SUB_MAX: usize = 4;
/// `SYS_MRECV`'s third argument: return -EAGAIN on an empty mailbox instead of blocking (ASCII "NOWAIT").
pub const MRECV_NOWAIT: u64 = 0x4E4F_5741_4954;

// =================================================================================================
// RING3RENAME (rmbp-ledger B608; SR111 UNAIDE2's two refusals the spec, SR98 UNAMETAL2's write ACL the model) — a
// path rename/move for ring 3, as a FLAG of `SYS_PATH_WRITE`, not a new number. The SELFDIAG request already carries
// two variable fields after its header — `[path]` then `[data]` — and a rename needs exactly two strings, so the
// layout admits it unchanged:
//
//   request  [path_len u16][flags u16 = PATH_W_RENAME][rsv u32 = 0][offset u64 = 0][from][to]
//            from = the path, to = the data: both absolute, 2..=PATH_IO_PATH_MAX, no empty / `.` / `..` component
//   return   0, or -errno
//
// PATH_W_RENAME is alone (no other flag beside it). The kernel renames `from` to `to` through the mount table AS THE
// CALLER under the volume's write ACL: the object that leaves (owner / `grants:<p>` write right / ROOTACL), the
// directory it leaves and the directory that receives it must all be writable by the caller. Same volume only, and
// that volume must be the native UnaFS root: an end on FAT (or any other foreign volume) is refused BY NAME with
// `-ENOTSUP` (SYS_RENAME stays the FAT root-name verb). A directory moves with its subtree; the object id does not
// change, so its owner / grants / attribute rows travel with it. `-EEXIST` when `to` exists, `-EINVAL` when `to`
// lies inside `from`, `-ENOENT` for a missing source or receiving directory, `-EACCES` by the ACL's word. Dispatched
// on both arches wherever `SYS_PATH_WRITE` is: x86's default `sys_pathwrite` (`path_write_as`) and `selfdiag`'s
// `path_fulfil` (x86 and aarch64). Wire: `[pathrename] from=<f> to=<t> principal=<p> -> ok` or `-> refused=<why>
// errno=<e>`.
// =================================================================================================

/// RING3RENAME: `SYS_PATH_WRITE` flag — rename `path` to the path carried as `data` (see the block above).
pub const PATH_W_RENAME: u16 = 1 << 4;
const _: () = assert!(PATH_W_RENAME & (PATH_W_TRUNC | PATH_W_MKDIRS | PATH_W_UNLINK | PATH_R_LIST) == 0);
// RING3PIPE (rmbp-ledger B609; SR111 UNAIDE2's owed: "a launched program runs detached and its output does not come
// back to the pane, because ring 3 has no pipe") — a launcher reads its child's console output. ONE verb pair:
//
//   create   `SYS_SPAWN_PATH(path_ptr, path_len, argv_ptr, argc | SPAWN_PIPE)` — the flag rides argc's high half
//            (argc is `argc & SPAWN_ARGC_MASK`; any other high bit is -EINVAL). The kernel reserves a pipe for the
//            CALLER before the child exists and binds it to the child's slot before the child can run, so no byte
//            the child writes is missed. The answer is the child's pid, exactly as without the flag: the pid NAMES
//            the pipe. -EAGAIN (`refused=pipe-table-full`) when PIPE_MAX pipes are live, before any spawn.
//   capture  every `SYS_WRITE` the child makes through its Console handle lands in the pipe's bounded ring
//            (PIPE_RING_BYTES); it is still printed on the console as before. A write that does not fit is cut
//            to what fits; the rest is DROPPED and counted (never blocks the child, never grows the ring).
//   read     `SYS_PIPE_READ(pid, buf_ptr, buf_len)` -> n > 0 bytes copied out (oldest first);
//            0 = EOF: the ring is drained AND the child has exited — the pipe is closed by that answer, and the
//                kernel says `[pipe] close pid=<p> bytes=<b> dropped=<d>`;
//            -EAGAIN = the ring is empty and the child still runs (poll it beside the input ring);
//            -EBADF = no live pipe with that pid; -EACCES = the pipe is another program's (only the launcher —
//                the slot and generation that asked for it — reads it; a capability, not a name).
//            `buf_len == 0` consumes nothing and answers the DROPPED byte count (>= 0).
//   write    SHELLABI (rmbp-ledger B612): `SYS_PIPE_WRITE(pid, buf_ptr, buf_len)` -> n > 0 bytes taken, each one
//            delivered into the CHILD's input ring as an `INPUT_EV_KEY_DOWN` carrying that byte — the event a key
//            press is, read by the child's ordinary `SYS_INPUT_POLL` drain, so a program reads a pipeline's input
//            exactly as it reads the keyboard. At most one input ring's worth is taken per call (the rest is the
//            caller's to resend); `buf_len == 0` delivers ONE end-of-input byte, `KEY_EOT` (0x04, what Ctrl+D
//            presses) and answers 0. -EAGAIN = the child's ring is full, or the child holds the keyboard focus
//            (the operator's keys are its input then — retry later); -EPIPE = the child has exited (the pipe may
//            still hold output to read); -ENOSYS = no live pipe with that pid (`[pipe] write … -> refused=no-pipe`);
//            -EACCES = the pipe is another program's. Only the launcher writes, on the same capability as `read`.
//   kill     SHELLABI: `SYS_KILL(pid)` -> 0 once the child is killed (or its kill is armed), reaped through the
//            same path as the kernel shell's `kill` (the scheduler's kill switch; the slot's teardown then makes
//            the pipe's EOF). THE TRUST GATE IS PARENTHOOD: only the launcher holding the child's live pipe may
//            kill it — anything else is refused by name, `[kill] pid=<p> by=<k> -> refused=not-my-child`
//            (-ESRCH no pipe with that pid, -EACCES another program's pipe); -ESRCH also when the child already
//            exited. Wire: `[pipe] kill pid=<p> by=<k> -> ok (<reap>)` or `-> refused=<why>`.
//   arches   both attach, over one arch-neutral table (the kernel's `pipe.rs`): x86 keys it by (slot, SLOT_GEN),
//            aarch64 (ARMPIPE, orin-ledger A108) by (ASID, ASID_GEN), so the `row=` / `by=` value on that arch's
//            wire is the ASID. Every answer and refusal above is the same on both; the kernel fixtures that drive
//            the verbs (`tests midden`, `tests una`) are built on both (ARMTESTS, orin-ledger A109).
//   teardown the child's slot teardown (its generation bump) is the EOF; a launcher that dies leaves its pipes to be
//            reclaimed at the next reserve.
// Numbered 70: the next free number after CURSORSHAPE's SYS_CURSOR_SHAPE (69), the tail-append order; SHELLABI's
// SYS_PIPE_WRITE 71 and SYS_KILL 72 follow it in the same order.
// =================================================================================================

/// `SYS_PIPE_READ(pid, buf_ptr, buf_len)` — see the block above.
pub const SYS_PIPE_READ: u64 = 70; // after CURSORSHAPE's SYS_CURSOR_SHAPE (69)
/// `SYS_SPAWN_PATH`'s argc flag: attach a pipe to the child's console output.
pub const SPAWN_PIPE: u64 = 1 << 32;
/// The argc count bits of `SYS_SPAWN_PATH`'s fourth argument (the high half carries flags).
pub const SPAWN_ARGC_MASK: u64 = 0xFFFF_FFFF;
/// Every flag `SYS_SPAWN_PATH` knows.
pub const SPAWN_FLAGS: u64 = SPAWN_PIPE;
/// One pipe's ring, in bytes (the child's output beyond what the launcher has read is cut at this).
pub const PIPE_RING_BYTES: usize = 64 * 1024;
/// Pipes live at once, system-wide.
pub const PIPE_MAX: usize = 8;
/// SHELLABI (B612): `SYS_PIPE_WRITE(pid, buf_ptr, buf_len)` — bytes into a SPAWN_PIPE child's input ring (see the block above).
pub const SYS_PIPE_WRITE: u64 = 71; // after RING3PIPE's SYS_PIPE_READ (70)
/// SHELLABI (B612): `SYS_KILL(pid)` — kill one of the caller's own SPAWN_PIPE children (see the block above).
pub const SYS_KILL: u64 = 72; // after SHELLABI's SYS_PIPE_WRITE (71)
/// SHELLABI: the end-of-input byte a zero-length `SYS_PIPE_WRITE` delivers — ASCII EOT, the byte Ctrl+D presses.
pub const KEY_EOT: u8 = 0x04;
/// SHELLABI: broken pipe — `SYS_PIPE_WRITE` to a child that has exited.
pub const EPIPE: i64 = -32;
const _: () = assert!(SYS_PIPE_READ == SYS_CURSOR_SHAPE + 1 && SYS_PIPE_WRITE == SYS_PIPE_READ + 1 && SYS_KILL == SYS_PIPE_WRITE + 1 && SPAWN_FLAGS & SPAWN_ARGC_MASK == 0 && ARGS_MAX as u64 <= SPAWN_ARGC_MASK);

// =================================================================================================
// STRIAMETAL (rmbp-ledger B618; LEDGER SR139 — Stria, CODEX §2 A/V, playing natively as APPS/STRIA.ELF) — ring 3's
// AUDIO OUT. Until this block a ring-3 program could draw (SYS_WIN_PRESENT) but not sound: the kernel played PCM only
// for itself (`drivers/hda_play.rs`, `play <file>`, the Player window). FOUR verbs, one stream:
//
//   open   `SYS_AUDIO_OPEN(rate, channels, bits)` -> handle > 0. rate AUDIO_RATE_MIN..=AUDIO_RATE_MAX Hz, channels 1|2,
//          bits 8|16 (unsigned 8-bit / signed 16-bit LE, interleaved) — anything else -EINVAL. ONE stream per program
//          (a second open while the caller holds one: -EEXIST) and one system-wide (the machine has one output
//          stream): another program's live stream, or the kernel's own player sounding, is -EBUSY. A machine with no
//          sink this arch drives is -ENODEV, refused BY NAME on the wire. The answer comes at once; the output path is
//          brought up on the kernel's device-service tick, never on the caller's 16 KiB syscall stack, so until it is
//          armed every write answers -EAGAIN (a program simply keeps offering its buffer).
//   write  `SYS_AUDIO_WRITE(handle, buf, len)` -> bytes taken (> 0, whole frames, at most AUDIO_WRITE_MAX per call) or
//          -EAGAIN (the ring is full or still arming — keep the bytes, offer them again). The stream starts once about
//          a ring's worth is queued; between writes it plays what it holds and counts an UNDERRUN for every period it
//          had to pad. `len == 0` is END OF STREAM: what is queued plays out, then the stream stops itself. -EBADF a
//          handle the caller does not hold; -EIO the stream died (its bring-up was refused, or the kernel's player took
//          the output) — close it, the clock is the caller's own from then on.
//   close  `SYS_AUDIO_CLOSE(handle)` -> 0: the stream stops NOW (nothing queued plays) and the output is free. -EBADF.
//   pos    `SYS_AUDIO_POS(handle, what)`: `what` = AUDIO_POS_PLAYED -> source frames PLAYED since the stream ran — the
//          clock a player syncs its pictures to; capped at the frames written, so an underrun HOLDS the clock instead
//          of running it over silence; 0 until the stream runs. AUDIO_POS_UNDERRUNS -> the stream's underrun count.
//          -EBADF, -EINVAL an unknown `what`.
//
// TEARDOWN is RING3PIPE's reap shape (B609): the stream is keyed by its opener's (row, generation) — x86's process
// slot and SLOT_GEN — so the owner's exit is seen as a generation that moved, and the next device-service tick stops
// the stream and frees the output (`[audio] close … reason=owner-exited`). A program that dies mid-song is silent
// within a tick, never a ring looping its last period.
//
// ARCHES. x86: over `drivers::hda::play` (the PLAYWAV ring: `start` / `feed` / `finish` / `stop`), built with
// UNAOS_HDATONE; an x86 kernel without it refuses `refused=no-hda-stream`. aarch64: refused by name,
// `[audio] open … -> refused=no-aarch64-sink (…)` — the Pi 4's audio is HDMI and PWM with no driver in this tree, the
// Orin's is its HDA behind the APE with no driver, QEMU virt carries no audio device; the program plays on the
// kernel's clock instead. WIRE: `[audio] open pid=<p> rate=<r> ch=<c> bits=<b> -> ok handle=<h>|refused=<why>`,
// `[audio] arm handle=<h> eff_rate=<e> resampled=<0|1> -> ok|refused=<why>`, `[audio] close handle=<h> pid=<p>
// reason=<close|owner-exited|superseded> frames=<f> underruns=<u>`.
// Numbered 73..=76: the next free numbers after SHELLABI's SYS_KILL (72), the tail-append order.
// =================================================================================================

/// STRIAMETAL (B618): `SYS_AUDIO_OPEN(rate, channels, bits)` — see the block above.
pub const SYS_AUDIO_OPEN: u64 = 73; // after SHELLABI's SYS_KILL (72)
/// STRIAMETAL (B618): `SYS_AUDIO_WRITE(handle, buf, len)` — PCM in; `len == 0` = end of stream.
pub const SYS_AUDIO_WRITE: u64 = 74; // after SYS_AUDIO_OPEN (73)
/// STRIAMETAL (B618): `SYS_AUDIO_CLOSE(handle)` — stop now, free the output.
pub const SYS_AUDIO_CLOSE: u64 = 75; // after SYS_AUDIO_WRITE (74)
/// STRIAMETAL (B618): `SYS_AUDIO_POS(handle, what)` — the stream's clock (frames played) or its underrun count.
pub const SYS_AUDIO_POS: u64 = 76; // after SYS_AUDIO_CLOSE (75)
/// `SYS_AUDIO_POS`'s `what`: source frames played (the A/V clock).
pub const AUDIO_POS_PLAYED: u64 = 0;
/// `SYS_AUDIO_POS`'s `what`: periods the stream padded because nothing was queued.
pub const AUDIO_POS_UNDERRUNS: u64 = 1;
/// The lowest and highest source rate `SYS_AUDIO_OPEN` takes (the output resamples what its codec refuses).
pub const AUDIO_RATE_MIN: u32 = 8_000;
pub const AUDIO_RATE_MAX: u32 = 48_000;
/// The most bytes one `SYS_AUDIO_WRITE` takes (a larger `len` is taken up to this, whole frames).
pub const AUDIO_WRITE_MAX: usize = 16 * 1024;
/// Device or resource busy — `SYS_AUDIO_OPEN` while another program's stream (or the kernel's player) holds the output.
pub const EBUSY: i64 = -16;
const _: () = assert!(
    SYS_AUDIO_OPEN == SYS_KILL + 1 && SYS_AUDIO_WRITE == SYS_AUDIO_OPEN + 1 && SYS_AUDIO_CLOSE == SYS_AUDIO_WRITE + 1 && SYS_AUDIO_POS == SYS_AUDIO_CLOSE + 1
        && AUDIO_POS_PLAYED != AUDIO_POS_UNDERRUNS && AUDIO_RATE_MIN < AUDIO_RATE_MAX && AUDIO_WRITE_MAX % 4 == 0
);

// =================================================================================================
// A11YTREE (rmbp-ledger B675; BP-bar-22: "accessibility lives in the window table") — THE ACCESSIBILITY TREE ON
// THE BUS. The kernel builds a role/name tree from the window manager's rows (each window's title and its owner's
// role: a ring-3 app or kernel furniture) and from the furniture's own tables (the menu bar's title boxes, the dock's
// pins, the Settings tab rows), focus = the window manager's focus; a ring-3 reader (a screen reader) asks for it with
// `BUS_VERB_A11Y_TREE` and speaks it.
//
// REQUEST body: empty (from node 1) or `[first lo, first hi]` — the 1-based node id to start the page at. Any other
// length is -EINVAL; outside a session the verb is -EACCES (window titles are the session user's).
// REPLY body: an [`A11Y_HDR_LEN`]-byte header — `total u16, first u16, count u16, focus u16` (LE; `focus` = the id of
// the focused node, 0 = none: the shell holds the keyboard) — then `count` nodes of [`A11Y_NODE_LEN`] bytes each:
//   0..2 id u16 (1-based, tree order: a parent precedes its children) · 2..4 parent u16 (0 = the root's) · 4 role ·
//   5 flags · 6 name_len (<= A11Y_NAME_MAX) · 7 reserved 0 · 8..16 rect x, y, w, h u16 (panel px) · 16..64 name (UTF-8,
//   zero-padded).
// A page holds at most [`A11Y_PAGE_MAX`] nodes; a reader pages with `first` until it has `total`. Appended at the
// tail so no existing line moves.
// ==========================================================================================

/// Bus verb: the accessibility tree (see the block above).
pub const BUS_VERB_A11Y_TREE: u8 = 25; // 24 is BUS_VERB_DROP_GET
const _: () = assert!(BUS_VERB_A11Y_TREE > BUS_VERB_DROP_GET && BUS_VERB_A11Y_TREE < BUS_VERB_REGISTER);
/// A node's name, at most this many UTF-8 bytes (cut at a character boundary).
pub const A11Y_NAME_MAX: usize = 48;
/// One node on the wire.
pub const A11Y_NODE_LEN: usize = 16 + A11Y_NAME_MAX;
/// The reply header: total, first, count, focus (four LE u16).
pub const A11Y_HDR_LEN: usize = 8;
/// The most nodes one reply body carries.
pub const A11Y_PAGE_MAX: usize = (BUS_BODY_MAX - A11Y_HDR_LEN) / A11Y_NODE_LEN;
const _: () = assert!(A11Y_NODE_LEN == 64 && A11Y_PAGE_MAX == 63 && A11Y_HDR_LEN + A11Y_PAGE_MAX * A11Y_NODE_LEN <= BUS_BODY_MAX);

/// Role: the desktop (the tree's root; its rect is the panel).
pub const A11Y_ROLE_DESKTOP: u8 = 1;
/// Role: a window a ring-3 program owns.
pub const A11Y_ROLE_WINDOW: u8 = 2;
/// Role: a window the kernel owns (furniture: the shell, the console, Settings, Quarry, a dialog, …).
pub const A11Y_ROLE_FURNITURE: u8 = 3;
/// Role: the menu bar.
pub const A11Y_ROLE_MENUBAR: u8 = 4;
/// Role: one menu-bar title (the app menu, a published title, the Window menu).
pub const A11Y_ROLE_MENU: u8 = 5;
/// Role: the dock (the taskbar under the Softy look).
pub const A11Y_ROLE_DOCK: u8 = 6;
/// Role: one dock tile.
pub const A11Y_ROLE_DOCK_TILE: u8 = 7;
/// Role: one Settings tab row.
pub const A11Y_ROLE_TAB: u8 = 8;
/// The highest role a reader can meet; above it a reader says "unknown", never guesses.
pub const A11Y_ROLE_LAST: u8 = A11Y_ROLE_TAB;

/// Flag: the node holds the keyboard focus (the window manager's focus).
pub const A11Y_F_FOCUSED: u8 = 1 << 0;
/// Flag: the node is not on the glass (a minimised window, one parked below the shell).
pub const A11Y_F_HIDDEN: u8 = 1 << 1;
/// Flag: the node is the selected one of its siblings (the open menu-bar title, the Settings tab shown).
pub const A11Y_F_SELECTED: u8 = 1 << 2;
/// Flag: the rect is the CONTAINER's (the dock strip, the Settings tab column) — the node's own box is not published.
pub const A11Y_F_PARENT_BOX: u8 = 1 << 3;

/// One accessibility node, decoded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct A11yNode {
    pub id: u16,
    pub parent: u16,
    pub role: u8,
    pub flags: u8,
    pub name_len: u8,
    pub name: [u8; A11Y_NAME_MAX],
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

impl A11yNode {
    /// The name's bytes.
    pub fn name(&self) -> &[u8] {
        &self.name[..(self.name_len as usize).min(A11Y_NAME_MAX)]
    }
}

/// `v` as a wire u16, saturating.
pub const fn a11y_u16(v: usize) -> u16 {
    if v > u16::MAX as usize { u16::MAX } else { v as u16 }
}

/// The longest prefix of `s` that is at most [`A11Y_NAME_MAX`] bytes and ends on a UTF-8 character boundary.
pub const fn a11y_name_cut(s: &[u8]) -> usize {
    if s.len() <= A11Y_NAME_MAX {
        return s.len();
    }
    let mut n = A11Y_NAME_MAX;
    while n > 0 && (s[n] & 0xC0) == 0x80 {
        n -= 1;
    }
    n
}

/// Encode the reply header into `out[..A11Y_HDR_LEN]`. `false` (nothing written) when `out` is short.
pub const fn a11y_hdr_put(total: u16, first: u16, count: u16, focus: u16, out: &mut [u8]) -> bool {
    if out.len() < A11Y_HDR_LEN {
        return false;
    }
    let v = [total, first, count, focus];
    let mut i = 0;
    while i < 4 {
        let b = v[i].to_le_bytes();
        out[2 * i] = b[0];
        out[2 * i + 1] = b[1];
        i += 1;
    }
    true
}

/// `(total, first, count, focus)` from a reply body, or `None` when it is shorter than the header or its `count`
/// nodes do not exactly fill the rest.
pub const fn a11y_hdr_get(body: &[u8]) -> Option<(u16, u16, u16, u16)> {
    if body.len() < A11Y_HDR_LEN {
        return None;
    }
    let total = u16::from_le_bytes([body[0], body[1]]);
    let first = u16::from_le_bytes([body[2], body[3]]);
    let count = u16::from_le_bytes([body[4], body[5]]);
    let focus = u16::from_le_bytes([body[6], body[7]]);
    if (count as usize) > A11Y_PAGE_MAX || body.len() != A11Y_HDR_LEN + count as usize * A11Y_NODE_LEN {
        return None;
    }
    Some((total, first, count, focus))
}

/// Encode `n` into `out[..A11Y_NODE_LEN]`. `false` (nothing written) when `out` is short or the name is too long.
pub const fn a11y_node_put(n: &A11yNode, out: &mut [u8]) -> bool {
    if out.len() < A11Y_NODE_LEN || n.name_len as usize > A11Y_NAME_MAX {
        return false;
    }
    let v = [n.id, n.parent];
    let r = [n.x, n.y, n.w, n.h];
    let mut i = 0;
    while i < 2 {
        let b = v[i].to_le_bytes();
        out[2 * i] = b[0];
        out[2 * i + 1] = b[1];
        i += 1;
    }
    out[4] = n.role;
    out[5] = n.flags;
    out[6] = n.name_len;
    out[7] = 0;
    i = 0;
    while i < 4 {
        let b = r[i].to_le_bytes();
        out[8 + 2 * i] = b[0];
        out[8 + 2 * i + 1] = b[1];
        i += 1;
    }
    i = 0;
    while i < A11Y_NAME_MAX {
        out[16 + i] = if i < n.name_len as usize { n.name[i] } else { 0 };
        i += 1;
    }
    true
}

/// Decode one node from `b[..A11Y_NODE_LEN]`; `None` when short, the reserved byte is set or the name length is
/// past [`A11Y_NAME_MAX`].
pub const fn a11y_node_get(b: &[u8]) -> Option<A11yNode> {
    if b.len() < A11Y_NODE_LEN || b[7] != 0 || b[6] as usize > A11Y_NAME_MAX {
        return None;
    }
    let mut name = [0u8; A11Y_NAME_MAX];
    let mut i = 0;
    while i < b[6] as usize {
        name[i] = b[16 + i];
        i += 1;
    }
    Some(A11yNode {
        id: u16::from_le_bytes([b[0], b[1]]),
        parent: u16::from_le_bytes([b[2], b[3]]),
        role: b[4],
        flags: b[5],
        name_len: b[6],
        name,
        x: u16::from_le_bytes([b[8], b[9]]),
        y: u16::from_le_bytes([b[10], b[11]]),
        w: u16::from_le_bytes([b[12], b[13]]),
        h: u16::from_le_bytes([b[14], b[15]]),
    })
}

#[cfg(test)]
mod a11ytree_tests {
    extern crate std;
    use super::*;
    #[test]
    fn a11y_wire_round_trip() {
        let mut name = [0u8; A11Y_NAME_MAX];
        name[..8].copy_from_slice(b"Settings");
        let n = A11yNode { id: 7, parent: 1, role: A11Y_ROLE_FURNITURE, flags: A11Y_F_FOCUSED, name_len: 8, name, x: 10, y: 20, w: 300, h: 200 };
        let mut out = [0u8; A11Y_HDR_LEN + A11Y_NODE_LEN];
        assert!(a11y_hdr_put(9, 7, 1, 7, &mut out));
        assert!(a11y_node_put(&n, &mut out[A11Y_HDR_LEN..]));
        assert_eq!(a11y_hdr_get(&out), Some((9, 7, 1, 7)));
        assert_eq!(a11y_node_get(&out[A11Y_HDR_LEN..]), Some(n));
        assert_eq!(a11y_node_get(&out[A11Y_HDR_LEN..]).unwrap().name(), b"Settings");
        assert!(a11y_hdr_get(&out[..A11Y_HDR_LEN + 1]).is_none());
        let long = "é".repeat(30);
        let k = a11y_name_cut(long.as_bytes());
        assert!(k <= A11Y_NAME_MAX && k % 2 == 0 && core::str::from_utf8(&long.as_bytes()[..k]).is_ok());
        assert_eq!(a11y_u16(70_000), u16::MAX);
    }
}
// ABIELF (rmbp-ledger B693, BP-bar-13, BP-ring3-15) — THE ABI VERSION. A program built against this crate at
// version N runs unchanged on every later build: `unaos/fixtures/ABIPROBE-v<N>.ELF` is that program, built ONCE
// and committed (with its .sha256), staged by the builder as APPS/ABIPROBE.ELF and run by `tests abielf`. The
// RULE (docs/dev/blueprint/ring3.md BP-ring3-15): an ADDITIVE change (a new number, flag, verb tag or errno at
// the file tail) keeps N. An INCOMPATIBLE change — a number re-meant, an argument moved, a layout or a documented
// answer changed — bumps N in the same commit AND commits a new fixture ELF beside the old one; the old fixture
// must still PASS, or the sheet says which surface it lost and why. Appended at the file tail; no line above moves.
// =================================================================================================

/// The una-abi version the tree speaks. `tests abielf` refuses a fixture that claims a higher one.
pub const ABI_VERSION: u32 = 1;

// =================================================================================================
// RAISEVERB (rmbp-ledger B722; BP-video-23, BP-bar-18) — A PROGRAM ASKS FOR ITS OWN WINDOW TO COME FORWARD. The
// kernel routes the ask to the window manager's focus policy (FOCUSSTEAL): the window is RAISED and handed the
// keyboard only when the user is talking to it — it already holds focus, or its program was launched by the user's
// verb (the glass or a typed line) within the verb window (2 s) — and otherwise its dock tile PULSES once and
// nothing moves. A program may ask only for a window it owns: another program's window is -EPERM.
//
// REQUEST body: [`WINDOW_RAISE_BODY_LEN`] bytes, `win u32` LE — the id `SYS_WIN_CREATE` returned. Any other length is
// -EINVAL; a free id is -EBADF; another owner's window is -EPERM.
// REPLY body (status 0): one byte, [`WINDOW_RAISE_GIVEN`] or [`WINDOW_RAISE_PULSED`].
// ADDITIVE (a new verb number at the tail): `ABI_VERSION` stays 1. A kernel with no arm for it answers -EINVAL.
// [`window_raise`] is the ring-3 helper (the caller passes its own syscall stub, so this crate stays asm-free and
// static-free). Appended at the tail so no existing line moves.
// =================================================================================================

/// Bus verb: raise the caller's own window (see the block above).
pub const BUS_VERB_WINDOW_RAISE: u8 = 26; // 25 is BUS_VERB_A11Y_TREE
const _: () = assert!(BUS_VERB_WINDOW_RAISE > BUS_VERB_A11Y_TREE && BUS_VERB_WINDOW_RAISE < BUS_VERB_REGISTER);
/// Not permitted: the window named is not the caller's (RAISEVERB's foreign ask).
pub const EPERM: i64 = -1;
/// The request body's length: `win u32` LE.
pub const WINDOW_RAISE_BODY_LEN: usize = 4;
/// Reply byte: the window came forward and holds the keyboard.
pub const WINDOW_RAISE_GIVEN: u8 = 1;
/// Reply byte: the user is elsewhere — the window stayed where it was and its dock tile pulsed once.
pub const WINDOW_RAISE_PULSED: u8 = 2;
/// The request frame's length.
pub const WINDOW_RAISE_FRAME_LEN: usize = BUS_HDR_LEN + WINDOW_RAISE_BODY_LEN;

/// The WINDOW_RAISE request frame for `win` under correlation id `corr`.
pub const fn window_raise_frame(win: u32, corr: u32) -> [u8; WINDOW_RAISE_FRAME_LEN] {
    let mut f = [0u8; WINDOW_RAISE_FRAME_LEN];
    f[0] = BUS_MAGIC[0];
    f[1] = BUS_MAGIC[1];
    f[2] = BUS_MAGIC[2];
    f[3] = BUS_MAGIC[3];
    f[4] = BUS_VERSION;
    f[5] = BUS_KIND_REQUEST;
    f[6] = BUS_VERB_WINDOW_RAISE;
    let c = corr.to_le_bytes();
    let l = (WINDOW_RAISE_BODY_LEN as u32).to_le_bytes();
    let w = win.to_le_bytes();
    let mut i = 0;
    while i < 4 {
        f[8 + i] = c[i];
        f[48 + i] = l[i];
        f[BUS_HDR_LEN + i] = w[i];
        i += 1;
    }
    f
}

/// The window id from a WINDOW_RAISE request body; `None` when the length is not [`WINDOW_RAISE_BODY_LEN`].
pub const fn window_raise_body_parse(body: &[u8]) -> Option<u32> {
    if body.len() != WINDOW_RAISE_BODY_LEN {
        return None;
    }
    Some(u32::from_le_bytes([body[0], body[1], body[2], body[3]]))
}

/// The verdict from a reply: `Ok(true)` given, `Ok(false)` pulsed, `Err(status)` refused (`-EIO` for a body that
/// is neither byte).
pub const fn window_raise_reply(status: i64, body: &[u8]) -> Result<bool, i64> {
    if status != 0 {
        return Err(status);
    }
    if body.len() != 1 {
        return Err(EIO);
    }
    match body[0] {
        WINDOW_RAISE_GIVEN => Ok(true),
        WINDOW_RAISE_PULSED => Ok(false),
        _ => Err(EIO),
    }
}

/// RAISEVERB's ring-3 helper: ask for window `win` (the caller's own) to come forward. `sys` is the program's own
/// syscall stub (`n, a0, a1, a2, a3 -> rc`); `rx` receives the reply (at least `BUS_HDR_LEN + 1` bytes; a frame
/// that is not this ask's reply is KEPT in `keep` for the program's reader, [`mbox_recv`] — MAILBOXKEEP SR177). `Ok(true)` = given,
/// `Ok(false)` = pulsed, `Err(-errno)` = refused or the bus failed.
pub fn window_raise(win: u32, rx: &mut [u8], keep: &mut MboxKeep, sys: fn(u64, u64, u64, u64, u64) -> i64) -> Result<bool, i64> {
    let corr = 0x5241_0000 | (win & 0xFFFF);
    let tx = window_raise_frame(win, corr);
    let (status, blen) = bus_ask(&tx, BUS_VERB_WINDOW_RAISE, corr, rx, keep, sys)?; // MAILBOXKEEP (SR177): the one wait fn
    window_raise_reply(status, &rx[BUS_HDR_LEN..BUS_HDR_LEN + blen])
}

#[cfg(test)]
mod raiseverb_tests {
    extern crate std;
    use super::*;
    #[test]
    fn raise_wire_round_trip() {
        let f = window_raise_frame(7, 0x5241_0007);
        assert_eq!(&f[0..4], &BUS_MAGIC);
        assert_eq!(f[6], BUS_VERB_WINDOW_RAISE);
        assert_eq!(window_raise_body_parse(&f[BUS_HDR_LEN..]), Some(7));
        assert_eq!(window_raise_body_parse(&f[BUS_HDR_LEN + 1..]), None);
        assert_eq!(window_raise_reply(0, &[WINDOW_RAISE_GIVEN]), Ok(true));
        assert_eq!(window_raise_reply(0, &[WINDOW_RAISE_PULSED]), Ok(false));
        assert_eq!(window_raise_reply(EPERM, &[]), Err(EPERM));
        assert_eq!(window_raise_reply(0, &[9]), Err(EIO));
    }
}

// KEYCHARS (rmbp-ledger B718, BP-input-19, BP-ring3-16) — A TYPED CHARACTER. Appended at the file tail; no line above
// moves. ADDITIVE (the ABIELF rule above, BP-ring3-15): a new event code, so ABI_VERSION stays 1 — a program built
// before it sees an unknown type and falls through its dispatch, exactly as it does for INPUT_EV_WHEEL.

/// Input-ring event: one CHARACTER the live keyboard layout typed (a press edge through the layout's tables, its dead
/// keys, AltGr and Compose — KEYMAPS B704), at or above U+0080. Payload = the Unicode scalar value (<= 0x10FFFF, so
/// bit 63 stays clear). A layout character below 0x80 arrives as [`INPUT_EV_KEY_DOWN`] carrying that byte, as every
/// key did before, so an ASCII reader needs no change. Numbered 13: 12 is [`INPUT_EV_DROP`].
pub const INPUT_EV_CHAR: u64 = 13;

/// The character an [`INPUT_EV_CHAR`] event carries (`None` for another type or a payload that is not a scalar value).
pub const fn input_ev_char(ev: u64) -> Option<char> {
    if input_ev_type(ev) != INPUT_EV_CHAR {
        return None;
    }
    char::from_u32((ev & 0x1F_FFFF) as u32)
}
const _: () = assert!(input_ev_pack(INPUT_EV_CHAR, 0x10_FFFF) < (1u64 << 63));

// =================================================================================================
// MICRING3 (rmbp-ledger B736; BP-audio-9, BP-bar-10/12) — THE MICROPHONE FROM RING 3. Three bus verbs reach the
// kernel's ONE capture seam (`audio::source`'s grant, Principia's `system.decisions.microphone.<app>`) under the
// program's own name (the launcher's, never the caller's word). One source per program; it closes on CLOSE, on
// Settings > Privacy's Revoke of that program's microphone decision, and when the program ends.
//
// AUDIO_SOURCE_OPEN  REQUEST body empty. REPLY (status 0): [`AUDIO_SOURCE_OPEN_REPLY_LEN`] bytes — `channels u8, bits
//   u8 (16), reserved u16 0, rate u32 LE, handle u32 LE` ([`audio_source_open_parse`]). Refusals: -EAGAIN = no kept
//   grant (the ask `<app> wants the microphone` is on the glass, or was answered Not now: poll again); -EBUSY = this
//   program holds its source already; -ENODEV = no microphone; -EPERM = the caller has no program name (a kernel
//   fixture blob) or claims the kernel recorder's.
// AUDIO_SOURCE_READ  REQUEST body `handle u32 LE`. REPLY (status 0): 0..=[`AUDIO_SOURCE_READ_MAX`] bytes of PCM
//   16-bit LE, whole frames, interleaved, from the capture ring — zero-timeout: an empty body = nothing captured since
//   the last read (the pipe opens on the next service pass). -EBADF = not this program's open handle; -EPERM = the
//   user revoked the grant and the source is closed (CLOSE the handle, or OPEN again: that asks).
// AUDIO_SOURCE_CLOSE REQUEST body `handle u32 LE`. REPLY status 0 (a revoked handle closes quietly); -EBADF.
// ADDITIVE (new verb numbers): `ABI_VERSION` stays 1; a kernel with no arm answers -EINVAL. Numbered 40..42, a
// 13-number gap after RAISEVERB's 26, so AUDIOMIX's playback verbs take 27.. without a collision. Appended at the tail
// so no existing line moves.
// =================================================================================================

/// Bus verb: open the program's microphone source (see the block above).
pub const BUS_VERB_AUDIO_SOURCE_OPEN: u8 = 40;
/// Bus verb: read captured PCM from the program's source.
pub const BUS_VERB_AUDIO_SOURCE_READ: u8 = 41;
/// Bus verb: close the program's source.
pub const BUS_VERB_AUDIO_SOURCE_CLOSE: u8 = 42;
const _: () = assert!(
    BUS_VERB_AUDIO_SOURCE_OPEN > BUS_VERB_WINDOW_RAISE
        && BUS_VERB_AUDIO_SOURCE_READ == BUS_VERB_AUDIO_SOURCE_OPEN + 1
        && BUS_VERB_AUDIO_SOURCE_CLOSE == BUS_VERB_AUDIO_SOURCE_READ + 1
        && BUS_VERB_AUDIO_SOURCE_CLOSE < BUS_VERB_REGISTER
);
/// OPEN's reply body: channels, bits, reserved, rate, handle.
pub const AUDIO_SOURCE_OPEN_REPLY_LEN: usize = 12;
/// READ's and CLOSE's request body: `handle u32` LE.
pub const AUDIO_SOURCE_HANDLE_LEN: usize = 4;
/// The most PCM bytes one READ answers (one bus body).
pub const AUDIO_SOURCE_READ_MAX: usize = BUS_BODY_MAX;

/// OPEN's reply body for a `channels` x 16-bit stream at `rate` Hz under `handle`.
pub const fn audio_source_open_reply(channels: u8, rate: u32, handle: u32) -> [u8; AUDIO_SOURCE_OPEN_REPLY_LEN] {
    let r = rate.to_le_bytes();
    let h = handle.to_le_bytes();
    [channels, 16, 0, 0, r[0], r[1], r[2], r[3], h[0], h[1], h[2], h[3]]
}

/// `(channels, bits, rate, handle)` from OPEN's reply body; `None` when the length is not
/// [`AUDIO_SOURCE_OPEN_REPLY_LEN`] or the handle is 0.
pub const fn audio_source_open_parse(body: &[u8]) -> Option<(u8, u8, u32, u32)> {
    if body.len() != AUDIO_SOURCE_OPEN_REPLY_LEN {
        return None;
    }
    let h = u32::from_le_bytes([body[8], body[9], body[10], body[11]]);
    if h == 0 {
        return None;
    }
    Some((body[0], body[1], u32::from_le_bytes([body[4], body[5], body[6], body[7]]), h))
}

/// The handle from a READ or CLOSE request body; `None` when the length is not [`AUDIO_SOURCE_HANDLE_LEN`] or it is 0.
pub const fn audio_source_handle_parse(body: &[u8]) -> Option<u32> {
    if body.len() != AUDIO_SOURCE_HANDLE_LEN {
        return None;
    }
    let h = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);
    if h == 0 { None } else { Some(h) }
}

#[cfg(test)]
mod micring3_tests {
    use super::*;
    #[test]
    fn source_wire_round_trip() {
        let r = audio_source_open_reply(1, 48_000, 7);
        assert_eq!(audio_source_open_parse(&r), Some((1, 16, 48_000, 7)));
        assert_eq!(audio_source_open_parse(&r[..11]), None);
        assert_eq!(audio_source_open_parse(&audio_source_open_reply(2, 44_100, 0)), None);
        assert_eq!(audio_source_handle_parse(&7u32.to_le_bytes()), Some(7));
        assert_eq!(audio_source_handle_parse(&0u32.to_le_bytes()), None);
        assert_eq!(audio_source_handle_parse(&[7, 0, 0]), None);
    }
}

// =================================================================================================
// ONEINSTANCE (rmbp-ledger B734; BP-ring3-18, BP-video-23, BP-bar-7/18) — A SECOND LAUNCH HANDS ITS ASK TO THE RUNNING
// PROGRAM. When the user's verb (the glass or a typed line) launches a program whose ELF is already running for this
// session as the same user with a window, the kernel does not spawn it again: it RAISES the running instance under the
// focus-steal rule (the user's verb -> given) and, when the launch carried an argument (a file path or a URL, argv[1]),
// delivers it to that instance as one OPEN_ARG frame in its mailbox. `new=1` (Shift-click on the dock, the tile menu's
// `New Window`) spawns another copy as before.
//
// FRAME (kernel -> program, the `bus_notice_to` shape): kind REPLY, verb [`BUS_VERB_OPEN_ARG`], corr 0, status 0, body
// = the argument's bytes (1..=[`OPEN_ARG_MAX`]). A program reads it on its `SYS_MRECV` drain ([`open_arg_body`]); a
// program that never reads it loses nothing (its window still came forward). ADDITIVE: `ABI_VERSION` stays 1; a ring-3
// REQUEST of this verb is -EINVAL. Appended at the tail so no existing line moves.
// =================================================================================================

/// Bus verb: the argument of a launch handed to the running instance (see the block above).
pub const BUS_VERB_OPEN_ARG: u8 = 27; // 26 is BUS_VERB_WINDOW_RAISE
const _: () = assert!(BUS_VERB_OPEN_ARG > BUS_VERB_WINDOW_RAISE && BUS_VERB_OPEN_ARG < BUS_VERB_REGISTER);
/// The longest argument an OPEN_ARG frame carries; a longer one is not delivered (the raise still happens).
pub const OPEN_ARG_MAX: usize = 1024;
const _: () = assert!(OPEN_ARG_MAX <= BUS_BODY_MAX);

/// The argument in a received frame: `Some(body)` when `frame` (the bytes `SYS_MRECV` returned) is a kernel-delivered
/// OPEN_ARG frame — magic, kind REPLY, verb [`BUS_VERB_OPEN_ARG`], corr 0, status 0, a body of 1..=[`OPEN_ARG_MAX`]
/// bytes inside the frame — else `None` (any other frame: the caller's drain treats it as before).
pub fn open_arg_body(frame: &[u8]) -> Option<&[u8]> {
    if frame.len() < BUS_HDR_LEN || frame[0..4] != BUS_MAGIC || frame[5] != BUS_KIND_REPLY || frame[6] != BUS_VERB_OPEN_ARG {
        return None;
    }
    if frame[8..16] != [0u8; 8] {
        return None; // corr 0 and status 0: the kernel's own delivery, never a reply to an ask
    }
    let n = u32::from_le_bytes([frame[48], frame[49], frame[50], frame[51]]) as usize;
    if n == 0 || n > OPEN_ARG_MAX || frame.len() < BUS_HDR_LEN + n {
        return None;
    }
    Some(&frame[BUS_HDR_LEN..BUS_HDR_LEN + n])
}

#[cfg(test)]
mod oneinstance_tests {
    extern crate std;
    use super::*;
    #[test]
    fn open_arg_frame_parse() {
        let mut f = [0u8; BUS_HDR_LEN + 5];
        f[0..4].copy_from_slice(&BUS_MAGIC);
        f[4] = BUS_VERSION;
        f[5] = BUS_KIND_REPLY;
        f[6] = BUS_VERB_OPEN_ARG;
        f[48..52].copy_from_slice(&5u32.to_le_bytes());
        f[BUS_HDR_LEN..].copy_from_slice(b"a.txt");
        assert_eq!(open_arg_body(&f), Some(&b"a.txt"[..]));
        f[8] = 1; // a correlated reply is not a delivery
        assert_eq!(open_arg_body(&f), None);
        f[8] = 0;
        f[6] = BUS_VERB_NOTICE;
        assert_eq!(open_arg_body(&f), None);
        f[6] = BUS_VERB_OPEN_ARG;
        assert_eq!(open_arg_body(&f[..BUS_HDR_LEN + 4]), None);
    }
}

// =================================================================================================
// RING3SCROLL (rmbp-ledger B778; BP-ring3-4, BP-input-10, BP-video-38) — A PROGRAM'S WINDOW ON THE WINDOW SYSTEM'S ONE
// SCROLL MODEL. A program whose content overflows a rectangle of its window REGISTERS that rectangle with the kernel —
// the content offset, the content extent, the viewport, the line grid, the gutter right of the viewport the scrollbar
// owns, and the ground under the bar — exactly as a kernel window calls `wm::scroll_set` from its paint. The window
// system then scrolls it the way it scrolls every window: the wheel over the viewport steps the model (three lines a
// detent, clamped to the line grid), the compositor paints the one scrollbar into the gutter, and the program is handed
// the NEW offset as one [`INPUT_EV_SCROLL`] event in its input ring; it repaints its viewport at that offset. A program
// re-registers from its paint whenever its offset, extent or viewport changed (its offset is the truth after a paint).
//
// REQUEST body: [`SCROLL_SET_BODY_LEN`] bytes, LE — `win u32` (SYS_WIN_CREATE's id), `offset u32`, `extent u32`,
// `vx u16, vy u16, vw u16, vh u16` (surface px), `line u16` (>= 1), `gutter u16` (>= 1, columns right of the viewport),
// `ground u32` (the program's ground colour under the bar). Any other length, line 0 or gutter 0 is -EINVAL; a free id
// is -EBADF; another program's window is -EPERM.
// REPLY body (status 0): one byte, [`SCROLL_SET_LIVE`] (the window system holds the model) or [`SCROLL_SET_NONE`] (the
// content fits, or the window has no compositor row: no model is held).
// ADDITIVE (a new verb number and a new event code at the tail): `ABI_VERSION` stays 1; a kernel with no arm for the verb
// answers -EINVAL; a program built before the event falls through the unknown type. Appended at the tail so no line
// above moves.
// =================================================================================================

/// Bus verb: register (or update, or drop) the caller's window's scroll model (see the block above).
pub const BUS_VERB_SCROLL_SET: u8 = 28; // 27 is BUS_VERB_OPEN_ARG; 40..=42 are the AUDIO_SOURCE verbs
const _: () = assert!(BUS_VERB_SCROLL_SET > BUS_VERB_OPEN_ARG && BUS_VERB_SCROLL_SET < BUS_VERB_AUDIO_SOURCE_OPEN);
/// The request body's length.
pub const SCROLL_SET_BODY_LEN: usize = 28;
/// The request frame's length.
pub const SCROLL_SET_FRAME_LEN: usize = BUS_HDR_LEN + SCROLL_SET_BODY_LEN;
/// Reply byte: the window system holds the model (the wheel scrolls it, the bar is painted).
pub const SCROLL_SET_LIVE: u8 = 1;
/// Reply byte: no model is held (the content fits, or the window has no compositor row).
pub const SCROLL_SET_NONE: u8 = 0;

/// Input-ring event: the window system scrolled one of this program's registered windows. Payload `[31:0]` = the NEW
/// content offset (surface px, already clamped to the registered line grid), `[47:32]` = the program's window id (the
/// id `SYS_WIN_CREATE` returned); bit 63 clear. Read it with [`input_ev_scroll`] on the WHOLE event ([`input_ev_payload`]
/// keeps only the low 32 bits). Numbered 14: 13 is [`INPUT_EV_CHAR`].
pub const INPUT_EV_SCROLL: u64 = 14;

/// One program's scroll model as it crosses the boundary (surface px).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ScrollSet {
    pub win: u32,
    pub offset: u32,
    pub extent: u32,
    pub viewport: (u16, u16, u16, u16),
    pub line: u16,
    pub gutter: u16,
    pub ground: u32,
}

/// The SCROLL_SET request frame for `s` under correlation id `corr`.
pub const fn scroll_set_frame(s: &ScrollSet, corr: u32) -> [u8; SCROLL_SET_FRAME_LEN] {
    let mut f = [0u8; SCROLL_SET_FRAME_LEN];
    f[0] = BUS_MAGIC[0];
    f[1] = BUS_MAGIC[1];
    f[2] = BUS_MAGIC[2];
    f[3] = BUS_MAGIC[3];
    f[4] = BUS_VERSION;
    f[5] = BUS_KIND_REQUEST;
    f[6] = BUS_VERB_SCROLL_SET;
    let c = corr.to_le_bytes();
    let l = (SCROLL_SET_BODY_LEN as u32).to_le_bytes();
    let w32 = [s.win, s.offset, s.extent];
    let w16 = [s.viewport.0, s.viewport.1, s.viewport.2, s.viewport.3, s.line, s.gutter];
    let g = s.ground.to_le_bytes();
    let b = BUS_HDR_LEN;
    let mut i = 0;
    while i < 4 {
        f[8 + i] = c[i];
        f[48 + i] = l[i];
        f[b + 24 + i] = g[i];
        let mut k = 0;
        while k < 3 {
            f[b + 4 * k + i] = w32[k].to_le_bytes()[i];
            k += 1;
        }
        i += 1;
    }
    let mut k = 0;
    while k < 6 {
        let v = w16[k].to_le_bytes();
        f[b + 12 + 2 * k] = v[0];
        f[b + 13 + 2 * k] = v[1];
        k += 1;
    }
    f
}

/// The model from a SCROLL_SET request body; `None` for another length, a line of 0 or a gutter of 0.
pub const fn scroll_set_body_parse(body: &[u8]) -> Option<ScrollSet> {
    if body.len() != SCROLL_SET_BODY_LEN {
        return None;
    }
    let s = ScrollSet {
        win: scroll_le32(body, 0),
        offset: scroll_le32(body, 4),
        extent: scroll_le32(body, 8),
        viewport: (scroll_le16(body, 12), scroll_le16(body, 14), scroll_le16(body, 16), scroll_le16(body, 18)),
        line: scroll_le16(body, 20),
        gutter: scroll_le16(body, 22),
        ground: scroll_le32(body, 24),
    };
    if s.line == 0 || s.gutter == 0 {
        return None;
    }
    Some(s)
}

const fn scroll_le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
const fn scroll_le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

/// The verdict from a reply: `Ok(true)` live, `Ok(false)` none, `Err(status)` refused (`-EIO` for a body that is
/// neither byte).
pub const fn scroll_set_reply(status: i64, body: &[u8]) -> Result<bool, i64> {
    if status != 0 {
        return Err(status);
    }
    if body.len() != 1 {
        return Err(EIO);
    }
    match body[0] {
        SCROLL_SET_LIVE => Ok(true),
        SCROLL_SET_NONE => Ok(false),
        _ => Err(EIO),
    }
}

/// The packed payload of an [`INPUT_EV_SCROLL`] event: window `win` (low 16 bits) scrolled to offset `off`.
pub const fn input_ev_scroll_payload(win: u32, off: u32) -> u64 {
    (((win & 0xFFFF) as u64) << 32) | off as u64
}
const _: () = assert!(input_ev_pack(INPUT_EV_SCROLL, input_ev_scroll_payload(0xFFFF, u32::MAX)) < (1u64 << 63));

/// `(window id, new offset)` from an [`INPUT_EV_SCROLL`] event (`None` for another type).
pub const fn input_ev_scroll(ev: u64) -> Option<(u32, u32)> {
    if input_ev_type(ev) != INPUT_EV_SCROLL {
        return None;
    }
    Some((((ev >> 32) & 0xFFFF) as u32, (ev & 0xFFFF_FFFF) as u32))
}

/// RING3SCROLL's ring-3 helper: register `s` for the caller's own window. `sys` is the program's own syscall stub;
/// `rx` receives the reply (at least `BUS_HDR_LEN + 1` bytes; a frame that is not this ask's reply is KEPT in
/// `keep` for [`mbox_recv`], the [`window_raise`] shape). `Ok(true)` = the window system holds the model, `Ok(false)` = none held, `Err(-errno)` =
/// refused or the bus failed (a kernel with no arm for the verb answers -EINVAL).
pub fn scroll_set(s: &ScrollSet, rx: &mut [u8], keep: &mut MboxKeep, sys: fn(u64, u64, u64, u64, u64) -> i64) -> Result<bool, i64> {
    let corr = 0x5343_0000 | (s.win & 0xFFFF);
    let tx = scroll_set_frame(s, corr);
    let (status, blen) = bus_ask(&tx, BUS_VERB_SCROLL_SET, corr, rx, keep, sys)?; // MAILBOXKEEP (SR177): the one wait fn
    scroll_set_reply(status, &rx[BUS_HDR_LEN..BUS_HDR_LEN + blen])
}

#[cfg(test)]
mod ring3scroll_tests {
    use super::*;
    #[test]
    fn scroll_set_wire_round_trip() {
        let s = ScrollSet { win: 3, offset: 120, extent: 4000, viewport: (0, 3, 282, 260), line: 10, gutter: 6, ground: 0x00FF_EEDD };
        let f = scroll_set_frame(&s, 0x5343_0003);
        assert_eq!(&f[0..4], &BUS_MAGIC);
        assert_eq!(f[6], BUS_VERB_SCROLL_SET);
        assert_eq!(scroll_set_body_parse(&f[BUS_HDR_LEN..]), Some(s));
        assert_eq!(scroll_set_body_parse(&f[BUS_HDR_LEN + 1..]), None);
        assert_eq!(scroll_set_body_parse(&scroll_set_frame(&ScrollSet { line: 0, ..s }, 0)[BUS_HDR_LEN..]), None);
        assert_eq!(scroll_set_body_parse(&scroll_set_frame(&ScrollSet { gutter: 0, ..s }, 0)[BUS_HDR_LEN..]), None);
        assert_eq!(scroll_set_reply(0, &[SCROLL_SET_LIVE]), Ok(true));
        assert_eq!(scroll_set_reply(0, &[SCROLL_SET_NONE]), Ok(false));
        assert_eq!(scroll_set_reply(EPERM, &[]), Err(EPERM));
        assert_eq!(scroll_set_reply(0, &[7]), Err(EIO));
        let ev = input_ev_pack(INPUT_EV_SCROLL, input_ev_scroll_payload(3, 90));
        assert_eq!(input_ev_scroll(ev), Some((3, 90)));
        assert_eq!(input_ev_scroll(input_ev_pack(INPUT_EV_WHEEL, 1)), None);
    }
}

// =================================================================================================
// MAILBOXKEEP (LEDGER SR177; BP-ring3-19) — A HELPER THAT WAITS FOR ITS REPLY NEVER DROPS ANOTHER FRAME. SYS_MRECV pops
// the HEAD of the caller's mailbox (its third argument knows only `MRECV_NOWAIT`; no peek, no selective receive), and
// the kernel holds back only an OPEN_ARG while a call is in flight. A helper that waits for ITS reply therefore meets
// whatever else is queued — a corr-0 PrefChanged push, a NOTICE ack, a late reply, an OPEN_ARG on a knob-off kernel —
// and used to skip it, which lost it. Now every reply-waiting helper waits through ONE fn, [`bus_ask`], which KEEPS each
// frame that is not its reply in the program's own [`MboxKeep`] (a caller-owned value: this crate stays static-free),
// and the program's mailbox reader receives through ONE fn, [`mbox_recv`], which hands the kept frames out first, oldest
// first, before anything still queued — so the program sees every frame, in the order the kernel queued it. The keep is
// bounded ([`MBOX_KEEP_BYTES`], two whole frames at the ceiling); a frame that does not fit lets the OLDEST kept frame
// go and counts it ([`MboxKeep::dropped`]) — bounded and counted, never silent. No kernel line, no new number:
// `ABI_VERSION` stays 1. Appended at the tail so no line above moves.
// =================================================================================================

/// The keep's byte budget: two whole frames at [`BUS_FRAME_MAX`], each behind its 2-byte length.
pub const MBOX_KEEP_BYTES: usize = 2 * (BUS_FRAME_MAX + 2);
const _: () = assert!(MBOX_KEEP_BYTES >= BUS_FRAME_MAX + 2 && BUS_FRAME_MAX <= u16::MAX as usize);
/// How many frames [`bus_ask`] receives before it answers `-EIO` (the helpers' bound before MAILBOXKEEP).
pub const BUS_ASK_TRIES: usize = 8;

/// One program's kept frames: a FIFO of `[len u16 LE][frame]` records, oldest at the front.
pub struct MboxKeep {
    buf: [u8; MBOX_KEEP_BYTES],
    used: usize,
    dropped: u32,
}

impl MboxKeep {
    /// An empty keep (for a program's `static mut`).
    pub const fn new() -> Self {
        MboxKeep { buf: [0; MBOX_KEEP_BYTES], used: 0, dropped: 0 }
    }
    /// No frame is kept.
    pub const fn is_empty(&self) -> bool {
        self.used == 0
    }
    /// Kept frames a full keep let go (oldest first), since the keep was made.
    pub const fn dropped(&self) -> u32 {
        self.dropped
    }
    /// The oldest record's frame length.
    fn head_len(&self) -> usize {
        u16::from_le_bytes([self.buf[0], self.buf[1]]) as usize
    }
    /// Remove the oldest record (the rest move down).
    fn pop_head(&mut self) {
        let rec = 2 + self.head_len();
        self.buf.copy_within(rec..self.used, 0);
        self.used -= rec;
    }
    /// Keep `frame` at the tail (clamped to [`BUS_FRAME_MAX`]); while it does not fit the OLDEST goes, counted.
    pub fn keep(&mut self, frame: &[u8]) {
        let n = frame.len().min(BUS_FRAME_MAX);
        while self.used + 2 + n > MBOX_KEEP_BYTES && self.used > 0 {
            self.pop_head();
            self.dropped = self.dropped.wrapping_add(1);
        }
        self.buf[self.used..self.used + 2].copy_from_slice(&(n as u16).to_le_bytes());
        self.buf[self.used + 2..self.used + 2 + n].copy_from_slice(&frame[..n]);
        self.used += 2 + n;
    }
    /// The oldest kept frame into `out` (at most `out.len()` bytes): `Some(length copied)`, `None` when empty.
    pub fn take(&mut self, out: &mut [u8]) -> Option<usize> {
        if self.used == 0 {
            return None;
        }
        let n = self.head_len();
        let m = n.min(out.len());
        out[..m].copy_from_slice(&self.buf[2..2 + m]);
        self.pop_head();
        Some(m)
    }
}

impl Default for MboxKeep {
    fn default() -> Self {
        Self::new()
    }
}

/// THE ONE WAIT: send the REQUEST `tx` and receive until the REPLY of `verb` under `corr` arrives (at most
/// [`BUS_ASK_TRIES`] frames); every other frame is KEPT in `keep` for [`mbox_recv`]. `Ok((status, body_len))` with the
/// reply's body at `rx[BUS_HDR_LEN..]`; `Err(-errno)` when the send or a receive failed, `Err(EIO)` after the tries.
/// `rx` must hold a whole frame ([`BUS_FRAME_MAX`]); `sys` is the program's own syscall stub.
pub fn bus_ask(tx: &[u8], verb: u8, corr: u32, rx: &mut [u8], keep: &mut MboxKeep, sys: fn(u64, u64, u64, u64, u64) -> i64) -> Result<(i64, usize), i64> {
    let st = sys(SYS_MSEND, tx.as_ptr() as u64, tx.len() as u64, 0, 0);
    if st != 0 {
        return Err(st);
    }
    let mut tries = 0;
    while tries < BUS_ASK_TRIES {
        tries += 1;
        let n = sys(SYS_MRECV, rx.as_mut_ptr() as u64, rx.len() as u64, 0, 0);
        if n < 0 {
            return Err(n);
        }
        let n = (n as usize).min(rx.len());
        if n < BUS_HDR_LEN || rx[0..4] != BUS_MAGIC || rx[5] != BUS_KIND_REPLY || rx[6] != verb || rx[8..12] != corr.to_le_bytes() {
            keep.keep(&rx[..n]); // not this ask's reply: the program's, kept for its reader
            continue;
        }
        let status = i32::from_le_bytes([rx[12], rx[13], rx[14], rx[15]]) as i64;
        let blen = (u32::from_le_bytes([rx[48], rx[49], rx[50], rx[51]]) as usize).min(n - BUS_HDR_LEN);
        return Ok((status, blen));
    }
    Err(EIO)
}

/// THE ONE READER: the oldest kept frame first (its length), else `SYS_MRECV(rx, rx.len(), flags)` (a frame length, or
/// `-EAGAIN` under [`MRECV_NOWAIT`] on an empty mailbox, or `-errno`).
pub fn mbox_recv(rx: &mut [u8], flags: u64, keep: &mut MboxKeep, sys: fn(u64, u64, u64, u64, u64) -> i64) -> i64 {
    if let Some(n) = keep.take(rx) {
        return n as i64;
    }
    sys(SYS_MRECV, rx.as_mut_ptr() as u64, rx.len() as u64, flags, 0)
}

#[cfg(test)]
mod mailboxkeep_tests {
    extern crate std;
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::vec::Vec;

    std::thread_local! {
        static Q: RefCell<VecDeque<Vec<u8>>> = RefCell::new(VecDeque::new());
        static ANSWER: RefCell<u8> = RefCell::new(0);
    }

    /// A kernel-shaped frame: kind, verb, corr, status, body.
    fn frame(kind: u8, verb: u8, corr: u32, status: i32, body: &[u8]) -> Vec<u8> {
        let mut f = std::vec![0u8; BUS_HDR_LEN + body.len()];
        f[0..4].copy_from_slice(&BUS_MAGIC);
        f[4] = BUS_VERSION;
        f[5] = kind;
        f[6] = verb;
        f[8..12].copy_from_slice(&corr.to_le_bytes());
        f[12..16].copy_from_slice(&status.to_le_bytes());
        f[48..52].copy_from_slice(&(body.len() as u32).to_le_bytes());
        f[BUS_HDR_LEN..].copy_from_slice(body);
        f
    }

    /// The fake kernel: MSEND queues the request's reply BEHIND what is already queued; MRECV pops the head.
    /// `cfg(test)`, host only: the fake's copy seam reads the helper's buffers by address, as the kernel does.
    #[allow(unsafe_code)]
    fn fake(n: u64, a0: u64, a1: u64, a2: u64, _a3: u64) -> i64 {
        match n {
            SYS_MSEND => {
                let tx = unsafe { core::slice::from_raw_parts(a0 as *const u8, a1 as usize) };
                let corr = u32::from_le_bytes([tx[8], tx[9], tx[10], tx[11]]);
                let b = ANSWER.with(|a| *a.borrow());
                Q.with(|q| q.borrow_mut().push_back(frame(BUS_KIND_REPLY, tx[6], corr, 0, &[b])));
                0
            }
            SYS_MRECV => match Q.with(|q| q.borrow_mut().pop_front()) {
                Some(f) => {
                    let rx = unsafe { core::slice::from_raw_parts_mut(a0 as *mut u8, a1 as usize) };
                    rx[..f.len()].copy_from_slice(&f);
                    f.len() as i64
                }
                None => {
                    assert_eq!(a2, MRECV_NOWAIT, "a blocking receive on an empty fake mailbox");
                    EAGAIN
                }
            },
            _ => ENOSYS,
        }
    }

    fn seed(frames: &[Vec<u8>], answer: u8) {
        Q.with(|q| *q.borrow_mut() = frames.iter().cloned().collect());
        ANSWER.with(|a| *a.borrow_mut() = answer);
    }

    #[test]
    fn scroll_set_keeps_a_push_queued_before_its_reply() {
        let pref = frame(BUS_KIND_REPLY, BUS_VERB_PREF_CHANGED, 0, 0, b"system.appearance.mode\0\"dark\"");
        let open = frame(BUS_KIND_REPLY, BUS_VERB_OPEN_ARG, 0, 0, b"a.txt");
        seed(&[pref.clone(), open.clone()], SCROLL_SET_LIVE);
        let mut keep = MboxKeep::new();
        let mut rx = std::vec![0u8; BUS_FRAME_MAX];
        let s = ScrollSet { win: 3, offset: 0, extent: 4000, viewport: (0, 3, 282, 260), line: 10, gutter: 6, ground: 0 };
        assert_eq!(scroll_set(&s, &mut rx, &mut keep, fake), Ok(true));
        let n = mbox_recv(&mut rx, MRECV_NOWAIT, &mut keep, fake);
        assert_eq!(&rx[..n as usize], &pref[..]);
        let n = mbox_recv(&mut rx, MRECV_NOWAIT, &mut keep, fake);
        assert_eq!(open_arg_body(&rx[..n as usize]), Some(&b"a.txt"[..]));
        assert_eq!(mbox_recv(&mut rx, MRECV_NOWAIT, &mut keep, fake), EAGAIN);
        assert!(keep.is_empty());
        assert_eq!(keep.dropped(), 0);
    }

    #[test]
    fn window_raise_keeps_a_notice_ack_and_reads_in_order() {
        let ack = frame(BUS_KIND_REPLY, BUS_VERB_NOTICE, 0, 0, &[]);
        let late = frame(BUS_KIND_REPLY, BUS_VERB_PREF_CHANGED, 0, 0, b"system.appearance.accent\0\"blue\"");
        seed(&[ack.clone()], WINDOW_RAISE_PULSED);
        let mut keep = MboxKeep::new();
        let mut rx = std::vec![0u8; BUS_FRAME_MAX];
        assert_eq!(window_raise(7, &mut rx, &mut keep, fake), Ok(false));
        Q.with(|q| q.borrow_mut().push_back(late.clone())); // queued after the helper returned
        let n = mbox_recv(&mut rx, MRECV_NOWAIT, &mut keep, fake);
        assert_eq!(&rx[..n as usize], &ack[..]); // the kept frame first ...
        let n = mbox_recv(&mut rx, MRECV_NOWAIT, &mut keep, fake);
        assert_eq!(&rx[..n as usize], &late[..]); // ... then the queue
        assert_eq!(mbox_recv(&mut rx, MRECV_NOWAIT, &mut keep, fake), EAGAIN);
    }

    #[test]
    fn a_full_keep_lets_the_oldest_go_and_counts_it() {
        let mut keep = MboxKeep::new();
        let big = |t: u8| frame(BUS_KIND_REPLY, BUS_VERB_NOTICE, t as u32, 0, &std::vec![t; BUS_BODY_MAX]);
        keep.keep(&big(1));
        keep.keep(&big(2));
        assert_eq!(keep.dropped(), 0);
        keep.keep(&big(3));
        assert_eq!(keep.dropped(), 1);
        let mut out = std::vec![0u8; BUS_FRAME_MAX];
        assert_eq!(keep.take(&mut out), Some(BUS_FRAME_MAX));
        assert_eq!(&out[..], &big(2)[..]);
        assert_eq!(keep.take(&mut out), Some(BUS_FRAME_MAX));
        assert_eq!(&out[..], &big(3)[..]);
        assert_eq!(keep.take(&mut out), None);
    }
}

// =================================================================================================
// PREFS-UNSET-BUS (rmbp-ledger B1166) — Principia's UNSET request beside PREF_GET/SET/LIST. Body = the GET address
// `<ns>.<key>`; kernel-fulfilled through `prefs_core::wire::fulfil_as` (SET's gate: -EACCES outside the session or past
// `prefs_core::cap::may_set` for the stamped caller); reply = 0 with the PREF_CHANGED unset form (`<ns>.<key>` NUL,
// `prefs_core::wire::unset_body`), -ENOENT already unset, -EINVAL malformed, -EIO the write. 24 (the number after
// PREF_DECLARE) is DROP_GET and 25..=28 are taken: 29 is the first free kernel verb. Appended at the file tail.
// =================================================================================================

/// Bus verb: unset one preference (the key reads its default again; session user only, SET's capability).
pub const BUS_VERB_PREF_UNSET: u8 = 29;
const _: () = assert!(BUS_VERB_PREF_UNSET > BUS_VERB_SCROLL_SET && BUS_VERB_PREF_UNSET < BUS_VERB_AUDIO_SOURCE_OPEN);

// =================================================================================================
// PREFS-UNSET-RELAY (rmbp-ledger B1186) — Principia's ring-3 UNSET tag beside R3PREF_SET (130). The kernel's preference
// client (`prefs_client.rs`) offers every PREF_UNSET (29) to whoever holds this tag (PREFS.ELF, judged by
// `bus_route`'s TAG_IMAGE) before the kernel fulfiller answers; PREFS.ELF forwards it to PREF_UNSET under its own
// stamped name. Body = the GET address `<ns>.<key>`; reply = PREF_UNSET's. 131 from any row but the kernel client is
// -EACCES (`bus_route::pref_gate`, the deputy door). Registrable range: not in BUS_VERB_ALL (130's precedent);
// pinned unique by the kernel's `smallfix4::REGISTRABLE`. Appended at the file tail.
// =================================================================================================

/// Principia's ring-3 unset tag (the kernel client's relay of PREF_UNSET).
pub const BUS_VERB_R3PREF_UNSET: u8 = 131;
const _: () = assert!(BUS_VERB_R3PREF_UNSET == BUS_VERB_R3PREF_SET + 1 && BUS_VERB_R3PREF_UNSET < BUS_VERB_HOLOCRON_FIRST);
// PATHREPLACE (VUGF2) — replace one file's contents in one step: a flag of SYS_PATH_WRITE.
//   request  [path_len u16][flags u16 = PATH_W_REPLACE][rsv u32 = 0][offset u64 = 0][path]   (no data in the request)
//   body     SYS_PATH_WRITE's 3rd and 4th arguments (pointer, length): the whole new contents
//   return   >= 0  saved. bit 0 = PATH_REPLACE_PLAIN: the volume keeps no versions (a plain atomic replace).
//                  bits 1.. = N, the oldest kept versions removed to make room (CommitStats::versions_dropped
//                  across the call); the app says "the oldest N kept versions were removed to make room".
//            PATH_REPLACE_IN_DOUBT  the save's commit could not be settled: the file may hold the old contents or the
//                  new; the app says "<name> may or may not be on the disk", never "unchanged".
//            any other negative errno: NOT saved and the file is unchanged (-ENOMEM, -ENOSPC, -EACCES, -EISDIR,
//                  -EBUSY, -EIO, -EINVAL; -EINVAL for a valid path means the kernel has no PATH_W_REPLACE).
pub const PATH_W_REPLACE: u16 = 1 << 5;
const _: () = assert!(PATH_W_REPLACE & (PATH_W_TRUNC | PATH_W_MKDIRS | PATH_W_UNLINK | PATH_R_LIST | PATH_W_RENAME) == 0);
pub const PATH_REPLACE_PLAIN: i64 = 1;
pub const PATH_REPLACE_IN_DOUBT: i64 = EINPROGRESS;
const _: () = assert!(PATH_REPLACE_IN_DOUBT < 0 && PATH_REPLACE_PLAIN == 1);
pub const WIN_LEGACY_MAX_EDGE: u32 = 288;

/// MEMROOM: `SYS_MEM_ROOM(which) -> bytes >= 0 / -EINVAL` — the bytes the caller may still take NOW, rounded down to 1 MiB:
/// `which` = MEM_ROOM_HEAP (its SYS_SBRK) or MEM_ROOM_SURFACE (a new window surface). The lesser of what its window has left and
/// what all programs together may still take; a snapshot (a later ask can still answer ENOMEM). The caller's own room only.
pub const SYS_MEM_ROOM: u64 = 79; // after SYS_AUDIO_POS (76); 77 and 78 are BIGWIN's CREATE2 / RESURFACE
pub const MEM_ROOM_HEAP: u64 = 0;
pub const MEM_ROOM_SURFACE: u64 = 1;
const _: () = assert!(SYS_MEM_ROOM == SYS_AUDIO_POS + 3);

/// MEMROOM: the `SYS_EXIT` status a ring-3 program uses when it ends because an allocation failed (its heap could not grow).
/// The kernel reads it as "closed by memory" only when the program's last ask was refused; any other status is an ordinary
/// exit. 12 = ENOMEM's magnitude.
pub const EXIT_OOM: u64 = 0x0C;
const _: () = assert!(EXIT_OOM != EXIT_STATUS_K2 && EXIT_OOM != EXIT_STATUS_MIDDEN);

// =================================================================================================
// BIGWIN (BP-ring3-9, BP-ring3-10, BP-video-8; R90, R108, R117, R120) — WINDOWS PAST THE LEGACY SLOT. SYS_WIN_CREATE (29)
// keeps its contract: edges 1..=288, the first window's surface at window base + 0x5000, the tiler's integer upscale.
// SYS_WIN_CREATE2 mints a window of real panel pixels, drawn 1:1, whose surface lives in the address space's surface
// region and is backed by memory outside the kernel heap; SYS_WIN_RESURFACE gives it a new surface, normally in answer to
// an INPUT_EV_WIN_RESIZE larger than the surface (WIN_F_RESIZABLE windows only). The info page gains a HEADER (0x24..0x3B)
// and, in a CREATE2 row, word 7 = the surface offset from the info page in 4 KiB pages (word 6 is then 0xFFFF_FFFF).
// Neither is written for a process that never calls CREATE2. ADDITIVE: ABI_VERSION stays 1; a kernel without the arms says -ENOSYS.
// =================================================================================================

/// `SYS_WIN_CREATE2(w, h, flags) -> win id / -errno`. The grant is min(w, edge) x min(h, edge) (ask for the most you can
/// use; read the row for what you got). -EINVAL: w or h is 0, or an unknown flag bit; -ENOMEM: no memory for the
/// surface, said on the wire and on the glass (SYS_MEM_ROOM says the room first).
pub const SYS_WIN_CREATE2: u64 = 77; // after SYS_AUDIO_POS (76)
/// `SYS_WIN_RESURFACE(win, w, h) -> 0 / -errno` — a fresh zeroed surface for a SYS_WIN_CREATE2 window, granted as
/// CREATE2 grants. On 0 the row describes it; the old surface stays mapped and shown until the next SYS_WIN_PRESENT or
/// SYS_WIN_PRESENT_ROWS on `win`, which retires it. -ENOMEM keeps the old one; -EINVAL for a SYS_WIN_CREATE window.
pub const SYS_WIN_RESURFACE: u64 = 78;
const _: () = assert!(SYS_WIN_CREATE2 == SYS_AUDIO_POS + 1 && SYS_WIN_RESURFACE == SYS_WIN_CREATE2 + 1);

/// Flag: a frame drag may ask past the surface (INPUT_EV_WIN_RESIZE larger than it); answer with SYS_WIN_RESURFACE.
/// A window without it keeps its surface as the drag's limit.
pub const WIN_F_RESIZABLE: u64 = 1 << 0;
/// Every flag bit this crate defines; any other bit is -EINVAL.
pub const WIN_F_ALL: u64 = WIN_F_RESIZABLE;

/// Info page header, byte offsets from the info page (u32 LE), written at the first CREATE2. Valid only when the word at
/// [`WIN_INFO_MAGIC_OFF`] reads [`WIN_INFO_MAGIC`].
pub const WIN_INFO_MAGIC_OFF: usize = 0x24;
/// 'UWH2' little-endian.
pub const WIN_INFO_MAGIC: u32 = 0x3248_5755;
/// The panel in device pixels.
pub const WIN_INFO_PANEL_W: usize = 0x28;
pub const WIN_INFO_PANEL_H: usize = 0x2C;
/// The largest content box a CREATE2 window may have, in device pixels (the work area less the chrome).
pub const WIN_INFO_EDGE_W: usize = 0x30;
pub const WIN_INFO_EDGE_H: usize = 0x34;
/// The panel's UI scale x 100 (200 on a 2.0 panel, R120): size logical things as `logical * SCALE_X100 / 100` pixels.
pub const WIN_INFO_SCALE_X100: usize = 0x38;
/// Per-window rows start here, one every [`WIN_INFO_ROW_BYTES`]; word 7 of a CREATE2 row is at [`WIN_INFO_ROW_PAGE_OFF`].
pub const WIN_INFO_ROW0: usize = 0x40;
pub const WIN_INFO_ROW_BYTES: usize = 0x20;
pub const WIN_INFO_ROW_PAGE_OFF: usize = 0x1C;
const _: () = assert!(WIN_INFO_MAGIC_OFF > 0x20 && WIN_INFO_SCALE_X100 + 4 <= WIN_INFO_ROW0 && WIN_INFO_ROW_PAGE_OFF + 4 == WIN_INFO_ROW_BYTES);

/// The surface VA of a CREATE2 row: the info page's VA plus word 7 pages; `None` for a row without one (word 7 == 0).
pub const fn win_info_surface_va(info_va: u64, row_page_off: u32) -> Option<u64> {
    if row_page_off == 0 { None } else { Some(info_va + (row_page_off as u64) * 4096) }
}

// =================================================================================================
// STRIACUT (LEDGER SR10301; the owner's word, 2026-12-22) — THE MODIFIERS HELD AT A MOUSE PRESS. An INPUT_EV_BUTTON
// payload's [7:0] stays the button bitmask; [15:8] says which of the two modifiers a press reads were down when the
// button's report was queued. A reader that masks the low byte (every program on the image) is unchanged. ADDITIVE.
// =================================================================================================

/// Modifier bits held at an [`INPUT_EV_BUTTON`], payload `[15:8]` (0 = none).
pub const INPUT_MOD_SHIFT: u8 = 1 << 0;
pub const INPUT_MOD_OPTION: u8 = 1 << 1;
/// The held modifiers of an [`INPUT_EV_BUTTON`] payload.
pub const fn input_ev_mods(payload: u64) -> u8 {
    (payload >> 8) as u8
}

// =================================================================================================
// ELESSAR0 (SHELLPLAT) — the desktop program's ONE syscall and ONE event verb. SYS_SHELL answers only the holder the
// kernel minted for the pinned image at session open (every op, known or not, is -EACCES for anyone else); verb 30
// is kernel->program only (-EINVAL from ring 3, OPEN_ARG's rule). Layers are kernel-minted rows (SHELL_OP_LAYER_OPEN).
// =================================================================================================
/// `SYS_SHELL(op, a1, a2, a3)` — the window-manager capability's calls (ops `SHELL_OP_*`).
pub const SYS_SHELL: u64 = 80;
/// The kernel's events to the desktop program: body `[kind u8][seq u32 LE][payload]`, kinds `SHELL_EV_*`.
pub const BUS_VERB_SHELL_EVENT: u8 = 30;
/// Pointer over a holder layer: `[47:32]` the layer's info-page row index (u16), `[31:16]` x, `[15:0]` y (i16, layer px).
pub const INPUT_EV_LAYER_PTR: u64 = 15;
pub const SHELL_OP_READY: u64 = 1;
pub const SHELL_OP_WAKE: u64 = 2;
pub const SHELL_OP_DISPLAY_GET: u64 = 3;
pub const SHELL_OP_LAYER_OPEN: u64 = 4;
pub const SHELL_OP_LAYER_SET: u64 = 5;
pub const SHELL_OP_LAYER_INPUT: u64 = 6;
pub const SHELL_OP_POST_LIST: u64 = 7;
pub const SHELL_OP_POST_READ: u64 = 8;
pub const SHELL_OP_POST_ACT: u64 = 9;
pub const SHELL_OP_BADGE: u64 = 10;
pub const SHELL_OP_TONE: u64 = 11;
pub const SHELL_BAND_BACKGROUND: u64 = 1;
pub const SHELL_BAND_EDGE: u64 = 2;
pub const SHELL_BAND_OVERLAY: u64 = 3;
pub const SHELL_EV_SESSION: u8 = 1;
pub const SHELL_EV_RESYNC: u8 = 2;
pub const SHELL_EV_DISPLAY: u8 = 3;
pub const SHELL_EV_POST: u8 = 4;
pub const SHELL_EV_BELL: u8 = 5;
pub const SHELL_EV_LEVEL: u8 = 6;
pub const SHELL_EV_ALERT: u8 = 7;
const _: () = assert!(SYS_SHELL == SYS_MEM_ROOM + 1 && BUS_VERB_SHELL_EVENT == BUS_VERB_PREF_UNSET + 1);
const _: () = assert!(INPUT_EV_LAYER_PTR == INPUT_EV_SCROLL + 1 && INPUT_EV_TYPE_SHIFT == 48);
/// Decode an [`INPUT_EV_LAYER_PTR`] event: (layer row index, x, y). `input_ev_payload` keeps only `[31:0]`, so the
/// layer index needs this decoder.
#[inline]
pub const fn input_ev_layer_ptr(ev: u64) -> (u16, i32, i32) {
    let (x, y) = input_ev_xy(ev & 0xFFFF_FFFF);
    (((ev >> 32) & 0xFFFF) as u16, x, y)
}

// =================================================================================================
// STRIATITLE — a program writes what its window shows in the window's title bar. The kernel puts the program's own name
// before it (`<name> - <text>`), so no window can call itself another program's; the Dock and the lists keep the name.
// =================================================================================================
/// `SYS_WIN_SET_TITLE(win, ptr, len) -> 0 / -errno` — UTF-8 at `ptr`, `len` 0 = the name alone. The first
/// [`WIN_TITLE_MAX`] bytes are kept, cut at a character; a control or direction character shows as `?`. `-EINVAL`: not
/// UTF-8, or a layer; `-EBADF`: no such window; `-EACCES`: another program's.
pub const SYS_WIN_SET_TITLE: u64 = 81;
pub const WIN_TITLE_MAX: usize = 48;
const _: () = assert!(SYS_WIN_SET_TITLE == SYS_SHELL + 1);

// =================================================================================================
// HELDHOME (LEDGER SR10305) — what a home folder that was set aside remembers. The spellings are on disks already.
// =================================================================================================
pub mod attr_keys_held {
    /// What every key below starts with.
    pub const PREFIX: &str = "una:held-";
    /// The name the folder had.
    pub const NAME: &str = "una:held-name";
    /// The owner row the seal replaced (`none` for a folder without one).
    pub const ROW: &str = "una:held-row";
    /// The account it belonged to.
    pub const UID: &str = "una:held-uid";
    /// The accounts store that account was in.
    pub const STORE: &str = "una:held-store";
    /// When it was set aside, unix seconds.
    pub const TIME: &str = "una:held-time";
}

// =================================================================================================
// WAITPID — a program waits for a child it started and reads how it ended.
//
//   SYS_WAIT_PID(pid, out_ptr, flags) -> 0 / -errno
//     pid      a child THIS program started with SYS_SPAWN_PATH, with or without SPAWN_PIPE.
//     out_ptr  a WaitStatus in the caller's memory, written on 0 and only then.
//     flags    0 = sleep in the kernel until the child ends; WAIT_NOHANG = answer at once.
//     errors   -EINVAL (an unknown flag bit), -ECHILD (not a child of the caller, or already collected), -EFAULT
//              (out_ptr is not writable memory of the caller; the record is kept), -EAGAIN (WAIT_NOHANG, still running).
//   The kernel keeps the record from the child's end until this call collects it or the caller ends, and gives the pid to
//   no other program meanwhile. Collecting neither needs the child's pipe read nor closes it.
// =================================================================================================

/// `SYS_WAIT_PID(pid, out_ptr, flags) -> 0 / -errno` — see the block above.
pub const SYS_WAIT_PID: u64 = 82; // after SYS_WIN_SET_TITLE (81)
/// How a child ended.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct WaitStatus {
    /// WAIT_EXITED, WAIT_KILLED or WAIT_FAULTED.
    pub kind: u32,
    /// Written 0.
    pub rsv: u32,
    /// See the kind.
    pub code: u64,
}
/// The child ended itself: `code` is the value it gave SYS_EXIT, all 64 bits.
pub const WAIT_EXITED: u32 = 0;
/// SYS_KILL or the operator ended the child: `code` is 0.
pub const WAIT_KILLED: u32 = 1;
/// The child faulted: `code` is the vector (x86_64) or the exception class (aarch64), 0 when the kernel has none.
pub const WAIT_FAULTED: u32 = 2;
/// Flag: answer -EAGAIN at once while the child runs.
pub const WAIT_NOHANG: u64 = 1 << 0;
const _: () = assert!(SYS_WAIT_PID == SYS_WIN_SET_TITLE + 1 && core::mem::size_of::<WaitStatus>() == 16);

// =================================================================================================
// SPAWNREQ — one call that starts a program with all that concerns it, a pipe, and a wait for several handles. The handles
// are the program's own table's (0 its input, 1 its output, 2 its error output).
// =================================================================================================

/// `SYS_SPAWN_REQ(req, len) -> pid / -errno`: start a program as the [`SpawnReq`] at `req` says, `len` being
/// [`SPAWN_REQ_LEN`], or the [`SpawnReqExtra`], `len` being [`SPAWN_REQ_EXTRA_LEN`].
///
/// The child has the three handles of `stdio` as its 0, 1 and 2, those of `extra` at the numbers it names, and no other.
/// They are duplicates: the caller still has,
/// and must close, its own. The caller's console among them stays the caller's: what the child writes goes where the
/// caller's own output goes, and what is typed to the caller the child can read. Words that do not fit the args page are
/// only in SYS_START_INFO's `START_ARGS`, and the page then has none. The child belongs to the caller: [`SYS_WAIT_PID`] and [`SYS_KILL`] work on it whatever its
/// handles are. All that concerns the child is in place before it runs.
///
/// -EINVAL (another `len`, a path or a word that is no text, a variable without a name, an extra number that is below 3,
/// too high or there twice), -EFAULT, -EBADF (a handle), -E2BIG
/// (over [`SPAWN_WORDS_MAX`]), -ENOENT, -EACCES, -EISDIR, -ENOEXEC (the file), -ENOTDIR, -ENOENT (`cwd` is no folder),
/// -ENOMEM, -EAGAIN (no room for one more program now).
pub const SYS_SPAWN_REQ: u64 = 83;
/// `SYS_PIPE(out) -> 0 / -errno`: make a pipe. Its read handle, then its write handle, go to the two `u64` at `out`.
///
/// Reading waits for at least one byte; 0 is the end, which comes when the pipe is empty and every duplicate of the write
/// handle is closed. Writing waits for room and never drops a byte; -EPIPE once every duplicate of the read handle is
/// closed. Any bytes, not only text. -EFAULT, -EMFILE and -ENOMEM make nothing.
pub const SYS_PIPE: u64 = 84;
/// `SYS_STOP_HANDLE() -> handle / -errno`: this program wants to be told when it is asked to stop, by Ctrl-C where it runs
/// in front or by [`SYS_STOP`]. While it has the handle open it is told and goes on; without one it is ended as by
/// [`SYS_KILL`]. A read of at least [`STOP_REQUEST_LEN`] bytes waits for the next request and gives its number, a `u64`: 1 for
/// the first, and one read for each. [`SYS_POLL`] tells with `POLL_READ`. Asked for again, it is a duplicate. -EMFILE.
pub const SYS_STOP_HANDLE: u64 = 85;
pub const STOP_REQUEST_LEN: usize = 8;
/// The kind of a [`SYS_STOP_HANDLE`], beside `FILE_KIND_*`.
pub const FILE_KIND_STOP: u32 = 5;
/// `SYS_STOP(pid) -> 0 / -errno`: ask a child of the caller, and every program that descends from it, to stop, also where one
/// between them has ended. Each is told or ended by its own rule ([`SYS_STOP_HANDLE`]). Nobody is waited for: [`SYS_WAIT_PID`]
/// tells how the child ended. -ECHILD (no child of the caller, or collected), -ESRCH (it has ended).
pub const SYS_STOP: u64 = 86;
/// `SYS_CONSOLE_SIZE(handle) -> columns | rows << 32`: how many characters the console of an input or output handle shows. 0 in
/// either half = unknown (a serial line). Nothing tells of a change: ask again. -ENOTTY: a file, a pipe, and a console whose output a
/// program takes that has not said it is a terminal ([`SYS_CONSOLE_SET_SIZE`]); `SYS_FILE_STAT` calls such a one a pipe.
pub const SYS_CONSOLE_SIZE: u64 = 88;
/// `SYS_POLL(items, count, ns) -> how many are ready`: wait until one of the `count` [`PollItem`]s at `items` is, at most
/// `ns` nanoseconds ([`NO_TIMEOUT`]: for ever); 0 = the time is up. -EBADF: one of them is no handle. -EINVAL: more than [`POLL_MAX`].
pub const SYS_POLL: u64 = 89;
pub const NO_TIMEOUT: u64 = u64::MAX;
/// `SYS_HOST_NAME(buf, len) -> length`: the machine's name, UTF-8, 1 to [`HOST_NAME_MAX`] bytes: the whole length, of which at most
/// `len` bytes are written; no zero byte.
pub const SYS_HOST_NAME: u64 = 99;
pub const HOST_NAME_MAX: usize = 253;
/// `SYS_CONSOLE_SET_SIZE(pid, size) -> 0 / -errno`: the caller is a terminal: what the program `pid` writes is shown in a window of
/// `size` = columns | rows << 32 (each below 65536, 0 = unknown). `pid`: one that the caller started with [`SPAWN_PIPE`]; it holds for
/// every program that shares its console. `pid` 0: for those the caller starts with SPAWN_PIPE from now on, known before they run;
/// with `size` 0 they have a plain pipe again, as before the first call. -ECHILD: no such program of the caller. -EINVAL: the size.
pub const SYS_CONSOLE_SET_SIZE: u64 = 146;
/// In [`SpawnReq::stdio`]: reads end at once, writes are taken and thrown away.
pub const HANDLE_NULL: u64 = u64::MAX;

/// What [`SYS_SPAWN_REQ`] reads.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SpawnReq {
    /// 1..=[`SPAWN_PATH_MAX`] bytes.
    pub path: SpawnArg,
    /// `args_len` [`SpawnArg`]s, the program's name first. None at all is the path alone.
    pub args: u64,
    pub args_len: u64,
    /// `env_len` [`SpawnArg`]s, each `NAME=value`: all the child gets.
    pub env: u64,
    pub env_len: u64,
    /// The child's working folder. Empty for the user's home, or none without a login.
    pub cwd: SpawnArg,
    pub stdio: [u64; 3],
}
pub const SPAWN_REQ_LEN: usize = 88;

/// The request for a child with more handles.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SpawnReqExtra {
    pub req: SpawnReq,
    /// `extra_len` [`SpawnHandle`]s (a count, not bytes). With 0 it is not looked at.
    pub extra: u64,
    pub extra_len: u64,
}
pub const SPAWN_REQ_EXTRA_LEN: usize = 104;

/// One more handle for the child.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnHandle {
    /// Its number in the child: 3 or more, below [`FILE_HANDLES_MAX`], each once.
    pub child: u64,
    /// The caller's handle, for as many numbers as wanted. Not [`HANDLE_NULL`].
    pub handle: u64,
}
pub const SPAWN_PATH_MAX: usize = 4096;
/// Bytes of all words and variables together, each with the zero byte that ends it.
pub const SPAWN_WORDS_MAX: usize = 2 << 20;

/// One handle [`SYS_POLL`] waits for.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollItem {
    pub handle: u64,
    /// `POLL_READ`, `POLL_WRITE`.
    pub want: u32,
    /// Written by the kernel. `POLL_END` is there without being asked for.
    pub ready: u32,
}
pub const POLL_ITEM_LEN: usize = 16;
/// The most items of one call: one for each handle a program can have.
pub const POLL_MAX: usize = 1024;
const _: () = assert!(core::mem::size_of::<SpawnReq>() == SPAWN_REQ_LEN && core::mem::size_of::<SpawnReqExtra>() == SPAWN_REQ_EXTRA_LEN && core::mem::size_of::<SpawnHandle>() == 16 && core::mem::offset_of!(SpawnReqExtra, extra) == SPAWN_REQ_LEN && core::mem::size_of::<PollItem>() == POLL_ITEM_LEN);

// NATIVETHREADS — what a threaded native program needs (Rust's std: thread, thread_local, Mutex, Condvar, park). Older
// programs are unchanged: 21/22/23 (spawn, exit, join) and 26 (futex) keep their meaning. On both arches SYS_EXIT ends
// the whole program, and so does a fault in any thread. SYS_THREAD_EXIT ends the calling thread; the last thread to leave
// that way ends the program with 0.
// =================================================================================================
/// `SYS_THREAD_PTR(op, value) -> 0 / the value / -EINVAL` — the calling thread's thread pointer: the FS base on x86_64,
/// TPIDR_EL0 on aarch64. Kept per thread. A program's start code sets it for its first thread (the loader builds no TLS
/// block); [`ThreadStart::tp`] sets it for the others. `value` must be below [`THREAD_PTR_END`].
pub const SYS_THREAD_PTR: u64 = 90;
pub const THREAD_PTR_GET: u64 = 0;
pub const THREAD_PTR_SET: u64 = 1;
/// One past the highest thread pointer (the lower half of a 48-bit address space).
pub const THREAD_PTR_END: u64 = 1 << 47;
/// `SYS_THREAD_START(desc, len) -> handle / -errno` — a new thread of the calling program, on whichever core has room.
/// `desc` points at a [`ThreadStart`], `len` is its size. The handle is for SYS_THREAD_JOIN or [`SYS_THREAD_DETACH`].
/// `-EFAULT`: desc, entry or sp is not the program's memory; `-EINVAL`: len, flags, tp or the map fields; `-EAGAIN`: no
/// memory for it. A joined or detached thread leaves nothing behind.
pub const SYS_THREAD_START: u64 = 91;
/// `SYS_FUTEX_WAIT_FOR(addr, expected, ns) -> 0 / -errno` — SYS_FUTEX's wait with a limit in nanoseconds, counted in
/// whole milliseconds rounded up; [`FUTEX_FOREVER`] is no limit. 0: woken (a wake may be spurious: check the word again);
/// `-EAGAIN`: the word is not `expected`, and nothing else; [`ETIMEDOUT`]: the time is up. The wake is SYS_FUTEX with FUTEX_WAKE.
pub const SYS_FUTEX_WAIT_FOR: u64 = 92;
pub const FUTEX_FOREVER: u64 = u64::MAX;
/// `SYS_THREAD_DETACH(handle) -> 0 / -ESRCH` — nobody will join this thread; the handle is gone at once.
pub const SYS_THREAD_DETACH: u64 = 93;
/// `SYS_QUERY_NUM(what) -> the number / -EINVAL` — one number, `what` is a `QUERY_*`.
pub const SYS_QUERY_NUM: u64 = 94;
/// Cores that run programs, at least 1.
pub const QUERY_CPUS: u64 = 0;
/// Nanoseconds since boot; never goes back.
pub const QUERY_BOOT_NS: u64 = 1;
/// The program's id, the same from each of its threads (SYS_GETINFO's `pid` is the calling thread's).
pub const QUERY_PID: u64 = 2;
/// The calling thread's own id.
pub const QUERY_TID: u64 = 3;
pub const ETIMEDOUT: i64 = -110;

/// What [`SYS_THREAD_START`] starts.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadStart {
    /// The first instruction, in the program's executable memory. Entered as if by a jump: no return address is on the
    /// stack, and no register but the argument's and the thread pointer holds anything. So is a program's first thread.
    pub entry: u64,
    /// The top of the thread's stack, 16-aligned: its stack pointer at `entry`, exactly.
    pub sp: u64,
    /// Given to `entry` in the first argument register.
    pub arg: u64,
    /// Its thread pointer ([`SYS_THREAD_PTR`]); 0 for none.
    pub tp: u64,
    /// Whole pages of [`SYS_MAP`]'s memory that the kernel unmaps when the thread ends with SYS_THREAD_EXIT and is off
    /// its stack, before a join returns; joined, detached or neither. `map_len` 0 for none.
    pub map_addr: u64,
    pub map_len: u64,
    /// 0. Any other value is `-EINVAL`.
    pub flags: u64,
}
const _: () = assert!(core::mem::size_of::<ThreadStart>() == 56);

// =================================================================================================
// NATIVEMEMORY — memory a native program asks for by the page: anonymous, or a file's.
//   where    x86_64: MAP_BASE_X86..MAP_END_X86, 504 GiB: the program's own 512 GiB (one entry of the top table) above the
//            window, the args page and the surfaces, which lie in its first 2 GiB. aarch64: MAP_BASE_ARM..MAP_END_ARM,
//            29 GiB: addresses have 39 bits there, and the machine's own memory is mapped below 480 GiB under every
//            program. The kernel chooses the address, the lowest hole that is long enough.
//   cost     memory with a right is counted against the program when the right is given, whole, with its page tables:
//            `-ENOMEM` is the call's answer, a later touch does not fail for it. Pages are filled at the first touch.
//            Memory without rights (PROT_NONE) costs nothing but the addresses. It all goes back when the program ends.
//   rights   PROT_READ, PROT_WRITE (reads too), PROT_EXEC (reads too), or PROT_NONE. Write and run together is `-EINVAL`.
//            Memory that was written may become PROT_EXEC: the kernel makes the instruction caches agree on every core
//            (a program cannot do that itself on aarch64), here and for files.
//   first stack   at the top of the area, over a page that is never there, counted as it is touched: USER_STACK_MAIN bytes,
//            or what PT_GNU_STACK declares if that is more. A program that declares less than USER_STACK_MAX, but not 0, has
//            exactly that at the top of its ELF window instead, whole from the start.
//   program  a file of 4 MiB or more is not copied: its segments are maps of it. Position-independent, it goes to the start
//            of the area; linked for an address, that must be in the area.
// =================================================================================================
/// `SYS_MAP(0, len, prot) -> address / -errno` — `len` bytes, rounded up to whole pages, all zero.
pub const SYS_MAP: u64 = 95;
/// `SYS_UNMAP(addr, len) -> 0 / -EINVAL` — whole pages, any that are mapped: a part of a map, or a range over the border
/// of maps that lie side by side. A page in it that is not mapped: `-EINVAL`, and nothing is done.
pub const SYS_UNMAP: u64 = 96;
/// `SYS_PROTECT(addr, len, prot) -> 0 / -errno` — the rights of whole pages; the range as in [`SYS_UNMAP`]. PROT_NONE gives
/// the pages back and keeps the addresses: what was there is gone, and they are zero (or the file's) when a right is given again.
pub const SYS_PROTECT: u64 = 97;
/// `SYS_MAP_FILE(handle, offset, len, prot) -> address / -errno` — the file's bytes from `offset`, a multiple of
/// [`MAP_PAGE`]. The handle was opened to read, and may be closed after. What is written is the program's own and never
/// reaches the file. Bytes after the file's end in its last page are zero; a page wholly after it is `-EINVAL`. The map
/// keeps the file: a new file under its name, or its removal, changes nothing. A page that cannot be read when it is
/// touched, or that the file no longer has, ends the program as a fault.
pub const SYS_MAP_FILE: u64 = 98;
pub const MAP_PAGE: u64 = 4096;
pub const PROT_NONE: u64 = 0;
pub const PROT_READ: u64 = 1;
pub const PROT_WRITE: u64 = 2;
pub const PROT_EXEC: u64 = 4;
pub const MAP_BASE_X86: u64 = USER_BASE_X86 + (8 << 30);
pub const MAP_END_X86: u64 = USER_BASE_X86 + (512 << 30);
pub const MAP_BASE_ARM: u64 = 483 << 30;
pub const MAP_END_ARM: u64 = 512 << 30;
pub const USER_STACK_MAIN: u64 = 8 << 20;

// =================================================================================================
// NATIVEFILE — HANDLES, FILES AND FOLDERS FOR NATIVE PROGRAMS (numbers 100..=129 are this block's).
//   handle   a small number of the program's own, the lowest that is free: a file, a folder, one end of a pipe, the console,
//            or nothing at all (reads end at once, writes are taken and thrown away). All threads share them, and all are
//            closed when the program ends, however it ends. A program starts with 0 its input, 1 its output, 2 its error
//            output. (The handles of the older calls 1, 11..=17, 59 and 60 are another set of numbers, and unchanged.)
//            A handle is the object, not its name: it stays on its file when the name is renamed, removed or replaced.
//   path     (pointer, length): UTF-8, 1..=FILE_PATH_MAX bytes, no NUL. From `/`, or from the program's current folder
//            when it does not start with `/`; `.` and `..` are resolved by the text of the path (there are no links).
//   offset   a byte position, or FILE_AT_POS: at the handle's position, which then moves past the bytes. Any other offset
//            leaves the position alone. A pipe and the console take only FILE_AT_POS (-ESPIPE).
//   answer   >= 0, or a negative errno. -EAGAIN: the disk stayed busy for the whole wait and nothing was changed.
// =================================================================================================

/// `SYS_FILE_OPEN(path, path_len, flags) -> handle / -errno`, `flags` = `FILE_O_*`. At least one of READ and WRITE.
/// A folder opens with READ alone (-EISDIR), for [`SYS_FILE_LIST`] and [`SYS_FILE_STAT`]. -EMFILE: too many handles.
pub const SYS_FILE_OPEN: u64 = 100;
/// `SYS_FILE_READ(handle, buf, len, offset) -> bytes`, 0 = the end. At most [`FILE_IO_MAX`] in one call. The console gives
/// what is typed as UTF-8, waits for at least one byte, and ends at Ctrl-D.
pub const SYS_FILE_READ: u64 = 101;
/// `SYS_FILE_WRITE(handle, buf, len, offset) -> bytes`. At most [`FILE_IO_MAX`] in one call. With `FILE_O_APPEND` the bytes
/// go to the end the file has at that moment, whatever the offset, and no other program's bytes come between or under them.
/// An offset past the end leaves zeros between.
pub const SYS_FILE_WRITE: u64 = 102;
/// `SYS_FILE_SEEK(handle, offset i64, whence) -> the new position`. Past the end is allowed; before the start is -EINVAL.
/// A folder takes only the start: its names are then given from the first again.
pub const SYS_FILE_SEEK: u64 = 103;
/// `SYS_FILE_STAT(handle, out, len) -> 0`: the first `len` bytes of a [`FileStat`], `len` >= [`USER_STAT_LEN`].
pub const SYS_FILE_STAT: u64 = 104;
/// `SYS_PATH_STAT(path, path_len, out, len) -> 0`: the same of a path. The caller must be allowed to read the object.
pub const SYS_PATH_STAT: u64 = 105;
/// `SYS_FILE_SET_LEN(handle, len) -> 0`: cut the file, or make it longer with zeros. The position stays.
pub const SYS_FILE_SET_LEN: u64 = 106;
/// `SYS_FILE_SYNC(handle) -> FILE_SYNC_* / -errno`: every write that answered before this call is sent to the disk and the
/// disk is told to keep it. -EIO: the disk refused, or it was reset since the last sync and may have lost some of it.
/// It may take 15 seconds.
pub const SYS_FILE_SYNC: u64 = 107;
/// `SYS_FILE_CLOSE(handle) -> 0`. The number is free again.
pub const SYS_FILE_CLOSE: u64 = 108;
/// `SYS_FILE_DUP(handle, onto) -> handle`: a second handle for the same open object, with the same position. `onto` is
/// [`FILE_DUP_ANY`], the lowest number that is free, or the number it is to have: what that one named is closed in the same
/// step. Onto itself does nothing. -EBADF: `onto` is not below [`FILE_HANDLES_MAX`].
pub const SYS_FILE_DUP: u64 = 109;
/// `SYS_FILE_LIST(folder handle, buf, len) -> bytes`, 0 = the end: the next names, as whole [`ListEntry`] records. The handle
/// keeps the place. The names are the folder's at the first call: one that is there throughout is given exactly once, one
/// that comes or goes meanwhile once or not at all. No `.` or `..`; a name whose object the caller may not read is left out.
/// -EINVAL: `len` is too short for the next record ([`LIST_MIN`] never is).
pub const SYS_FILE_LIST: u64 = 110;
/// `SYS_FOLDER_MAKE(path, path_len) -> 0`. -EEXIST: there is something of that name. -ENOENT: its parent is not there.
pub const SYS_FOLDER_MAKE: u64 = 111;
/// `SYS_FOLDER_REMOVE(path, path_len) -> 0`: an empty folder. -ENOTEMPTY, -ENOTDIR.
pub const SYS_FOLDER_REMOVE: u64 = 112;

/// `SYS_PATH_RENAME(from, from_len, to, to_len) -> 0`: rename or move a file or folder on one volume, in one step. A file `to` is
/// replaced by a file, an empty folder `to` by a folder, and at no time is there no `to`; who has the old `to` open keeps it. The
/// name keeps the access rows of the file it had. The same name twice does nothing. -EXDEV: two volumes. -EISDIR, -ENOTDIR,
/// -ENOTEMPTY. -EINVAL: into itself. -ENOTSUP: `to` exists on a volume that cannot replace in one step.
/// After a power cut `to` is whole, the old one or the new one, on UnaFS and on FAT: one write is the step.
/// On FAT a cut may leave the name `from` beside the new `to`, which this system mends when it next mounts the disk, and the room of
/// the old one lost until a checker frees it. If another system wrote to the disk between, the mended file may have the name `from`
/// and not `to`: a name is lost then, not the contents. Another system's checker may cut one of the two short. A FAT on a disk
/// that does not tell when a write is on the medium, a USB stick, promises the order of the writes only as far as the disk keeps it.
/// A folder on FAT keeps its parent.
pub const SYS_PATH_RENAME: u64 = 113;
/// `SYS_PATH_REMOVE(path, path_len) -> 0`: remove a file (-EISDIR for a folder). Who has it open keeps it until the last close.
pub const SYS_PATH_REMOVE: u64 = 114;
/// `SYS_FOLDER_GET(buf, len) -> length`: the program's current folder, where relative paths start: the whole length, of which at
/// most `len` bytes are written. At the start it is the folder its launcher gave it, or its person's home, or `/`.
pub const SYS_FOLDER_GET: u64 = 115;
/// `SYS_FOLDER_SET(path, path_len) -> 0`: a folder the program may read (-ENOTDIR). For all its threads.
pub const SYS_FOLDER_SET: u64 = 116;
/// `SYS_START_INFO(which, buf, len) -> length`: `START_*`, what the program was started with: the whole length, of which at most
/// `len` bytes are written. It does not change while the program runs. -ENOENT: there is none.
pub const SYS_START_INFO: u64 = 117;
/// `SYS_FILE_LOCK(handle, op) -> 0`, `op` = `FILE_LOCK_*`: a lock on the whole of a file or folder, however the handle was opened. It
/// stops other lockers, never a read or a write. The holder is the open object: duplicates of a handle, in whatever program, are one
/// holder, and it is given back when the last of them is closed. It stays on its file when the name is renamed, removed or replaced.
/// A TRY looks only at what is held: -EAGAIN at once. The others wait in order, a shared one behind an exclusive one that came first.
/// Asked again by its holder: the same kind is 0, shared for exclusive is 0. Exclusive for shared: a TRY that fails keeps the shared
/// one, a wait gives it back first. UNLOCK without a lock is 0. -EINVAL: another `op`, a pipe, the console.
pub const SYS_FILE_LOCK: u64 = 118;
/// `SYS_FILE_SET_TIMES(handle, times, len) -> STAT_HAS_* / -errno`: set the times of a file or folder that `times.flags`
/// names, on any handle to it, if the caller may change it (-EACCES). The answer is which of them the volume kept. Rounded down:
/// UnaFS to 1 s; a FAT to 2 s, and to the day for `accessed`. A later write or change of length sets `modified` as always, a close or
/// a sync does not. After an error nothing is changed. -EINVAL: another flag or length, a nanosecond part that is a second or more, a
/// time the volume has no form for (a FAT: before 1980, after 2107; UnaFS: 1970-01-01 00:00:00 itself), a pipe, the console. A file
/// on a FAT that has lost its name keeps none: 0. -ENOTSUP: the volume cannot.
pub const SYS_FILE_SET_TIMES: u64 = 119;
/// `SYS_FILE_FLAGS(handle, mask, value) -> the FILE_FLAG_* it had`: those in `mask` become as in `value`; `mask` 0 only asks. They are
/// the handle's own: every new handle starts with none, a duplicate and a child's too. -EINVAL: a flag in `mask` that there is not.
pub const SYS_FILE_FLAGS: u64 = 120;

pub const FILE_LOCK_SHARED: u64 = 1;
pub const FILE_LOCK_EXCLUSIVE: u64 = 2;
pub const FILE_LOCK_TRY_SHARED: u64 = 3;
pub const FILE_LOCK_TRY_EXCLUSIVE: u64 = 4;
pub const FILE_LOCK_UNLOCK: u64 = 5;


/// A read or write that would wait answers -EAGAIN at once: a read gives what is there, a write takes what fits. It counts at the
/// start of a call. Files and folders never wait in this sense, and [`SYS_FILE_LOCK`] does not look at it.
pub const FILE_FLAG_NOWAIT: u64 = 1;

/// For [`SYS_FILE_SET_TIMES`]: Unix seconds and nanoseconds, as in [`FileStat`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileTimes {
    /// [`STAT_HAS_MTIME`], [`STAT_HAS_ACCESSED`]: which to set.
    pub flags: u32,
    pub reserved: u32,
    pub modified: u64,
    pub accessed: u64,
    pub modified_ns: u32,
    pub accessed_ns: u32,
}
pub const FILE_TIMES_LEN: usize = 32;
const _: () = assert!(core::mem::size_of::<FileTimes>() == FILE_TIMES_LEN);
/// Its environment: each `NAME=value` ended by a zero byte.
pub const START_ENV: u64 = 0;
/// The folder it was started in: its launcher's word, or its person's home.
pub const START_FOLDER: u64 = 1;
/// The path of the program itself.
pub const START_PROGRAM: u64 = 2;
/// Its arguments, its name first, each ended by a zero byte: all of them, where the page at `USER_ARGS_VA` has them only when they
/// fit. -ENOENT: its launcher recorded none here, and they are on the page.
pub const START_ARGS: u64 = 3;

pub const FILE_O_READ: u64 = 1 << 0;
pub const FILE_O_WRITE: u64 = 1 << 1;
/// Every write goes to the end (needs WRITE).
pub const FILE_O_APPEND: u64 = 1 << 2;
/// Make the file when there is none (needs WRITE).
pub const FILE_O_CREATE: u64 = 1 << 3;
/// Make the file, and -EEXIST when the name is taken; the look and the making are one step (needs WRITE).
pub const FILE_O_CREATE_NEW: u64 = 1 << 4;
/// Empty the file (needs WRITE).
pub const FILE_O_TRUNCATE: u64 = 1 << 5;
pub const FILE_O_ALL: u64 = (1 << 6) - 1;

pub const FILE_AT_POS: u64 = u64::MAX;
pub const FILE_DUP_ANY: u64 = u64::MAX;
pub const FILE_SEEK_START: u64 = 0;
pub const FILE_SEEK_CURRENT: u64 = 1;
pub const FILE_SEEK_END: u64 = 2;
pub const FILE_PATH_MAX: usize = 4096;
pub const FILE_IO_MAX: usize = 1024 * 1024;
pub const FILE_HANDLES_MAX: usize = 1024;

/// The disk said that it is on the medium.
pub const FILE_SYNC_MEDIUM: i64 = 0;
/// Every write reached the disk; this kind of disk (a USB stick) does not say when it is on the medium.
pub const FILE_SYNC_SENT: i64 = 1;

/// What a handle or a path is: [`UserStat`], with the same values, and more after it. Times are Unix seconds and
/// nanoseconds; one the volume does not keep has no flag and is 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileStat {
    /// `FILE_KIND_*`.
    pub kind: u32,
    /// [`STAT_HAS_ID`], [`STAT_HAS_MTIME`], [`STAT_HAS_CREATED`], [`STAT_HAS_ACCESSED`].
    pub flags: u32,
    /// Length in bytes; 0 for all but a file.
    pub size: u64,
    /// With `volume`: the same two numbers mean the same file, as long as it exists.
    pub id: u64,
    /// Last change of the contents.
    pub modified: u64,
    pub volume: u64,
    pub created: u64,
    pub accessed: u64,
    pub modified_ns: u32,
    pub created_ns: u32,
    pub accessed_ns: u32,
    pub reserved: u32,
}
pub const FILE_STAT_LEN: usize = 72;
pub const FILE_KIND_FILE: u32 = 0;
pub const FILE_KIND_FOLDER: u32 = 1;
pub const FILE_KIND_PIPE: u32 = 2;
pub const FILE_KIND_CONSOLE: u32 = 3;
pub const FILE_KIND_NULL: u32 = 4;
/// NATIVENET: [`SYS_NET_SOCKET`].
pub const FILE_KIND_SOCKET: u32 = 5;
pub const STAT_HAS_CREATED: u32 = 4;
pub const STAT_HAS_ACCESSED: u32 = 8;

/// What precedes each name of [`SYS_FILE_LIST`]. The next record is `size` bytes after this one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListEntry {
    /// 0: not known without a look at the object.
    pub id: u64,
    /// This header, the name and up to 7 bytes of 0, so that it is a multiple of 8.
    pub size: u16,
    pub name_len: u16,
    /// `FILE_KIND_*`.
    pub kind: u32,
}
pub const LIST_ENTRY_LEN: usize = 16;
pub const LIST_MIN: usize = 1024;

/// What a handle is asked for, and is, in a wait for several (`PollItem`): a read, or a write, would not wait.
pub const POLL_READ: u32 = 1;
pub const POLL_WRITE: u32 = 2;
/// The other end is closed: reading gives what is left and then 0.
pub const POLL_END: u32 = 4;

/// The two paths are on different volumes.
pub const EXDEV: i64 = -18;
/// The program has its share of handles.
pub const EMFILE: i64 = -24;
/// A pipe or the console has no places.
pub const ESPIPE: i64 = -29;
/// The folder has something in it.
pub const ENOTEMPTY: i64 = -39;

const _: () = assert!(core::mem::size_of::<FileStat>() == FILE_STAT_LEN && core::mem::offset_of!(FileStat, volume) == USER_STAT_LEN);
const _: () = assert!(core::mem::size_of::<ListEntry>() == LIST_ENTRY_LEN);
const _: () = assert!(SYS_FILE_OPEN == 100 && SYS_START_INFO == 117);

// =================================================================================================
// NATIVENET — sockets as handles: 121 to 132 (133 is kept for the list of name servers). Rust's `std::net` and the C library sit on these.
//
// A socket is one more kind of handle, [`FILE_KIND_SOCKET`]: SYS_FILE_READ, SYS_FILE_WRITE (connected ones, at
// [`FILE_AT_POS`]), SYS_FILE_CLOSE, SYS_FILE_DUP, SYS_FILE_FLAGS and SYS_POLL work on it. Its options, its errors and its
// connection are the socket's, shared by duplicates and children; only [`FILE_FLAG_NOWAIT`] is the handle's. A `len` that
// goes with a struct is the struct's size, else -EINVAL. Another kind of handle is -ENOTSOCK. A name the caller may not
// reach (the person said "never") is -EPERM; while the person is being asked a call waits, or says -EAGAIN / -EINPROGRESS.
// 127.0.0.0/8, ::1 and the machine's own address are the machine itself, with or without a network, and ask nobody.
// =================================================================================================

/// `SYS_NET_SOCKET(family, kind) -> handle`: [`NET_V4`] or [`NET_V6`]; [`NET_STREAM`] or [`NET_DATAGRAM`]. -EAFNOSUPPORT, -EINVAL,
/// -EMFILE (the program's share), -ENFILE (the machine's), -ENOMEM.
pub const SYS_NET_SOCKET: u64 = 121;
/// `SYS_NET_BIND(handle, addr, len) -> 0`: port 0 = a free one. -EADDRINUSE; -EADDRNOTAVAIL: not this machine's; -EINVAL: bound
/// already, or the wrong family. A closed connection never keeps a port.
pub const SYS_NET_BIND: u64 = 122;
/// `SYS_NET_CONNECT(handle, addr, len) -> 0`: a stream waits until there is a connection. -ECONNREFUSED, -ECONNRESET, -ENETUNREACH,
/// -EHOSTUNREACH, -EADDRNOTAVAIL, -ETIMEDOUT; -EINPROGRESS: it goes on, and POLL_WRITE says when it is over; -EALREADY, -EISCONN. A
/// datagram socket hears and sends to this peer alone from now on; family 0 undoes that.
pub const SYS_NET_CONNECT: u64 = 123;
/// `SYS_NET_LISTEN(handle, backlog) -> 0`: not bound = on a free port. The backlog may be lowered.
pub const SYS_NET_LISTEN: u64 = 124;
/// `SYS_NET_ACCEPT(handle, addr, len) -> handle`: the next connection; who it is goes to `addr`, 0 = not wanted. It has the
/// listener's options, and waits. -EINVAL: not listening. -EMFILE and -ENFILE leave the connection where it was.
pub const SYS_NET_ACCEPT: u64 = 125;
/// `SYS_NET_SEND(handle, msg, len) -> bytes`: a [`NetMsg`]. `addr.family` 0 = to the connected peer. An empty datagram is sent.
/// -ENOTCONN, -EDESTADDRREQ, -EISCONN (a stream with an address), -EMSGSIZE (nothing was sent), -EACCES (see [`NET_OPT_BROADCAST`]).
pub const SYS_NET_SEND: u64 = 126;
/// `SYS_NET_RECV(handle, msg, len) -> bytes`: a [`NetMsg`]; the kernel writes `addr`, who sent it, and `got`.
pub const SYS_NET_RECV: u64 = 127;
/// `SYS_NET_SHUTDOWN(handle, how) -> 0`: 1 reading, 2 writing, 3 both; again is 0 too. -ENOTCONN.
pub const SYS_NET_SHUTDOWN: u64 = 128;
/// `SYS_NET_ADDR(handle, which, out, len) -> 0`: a [`NetAddr`]: 0 its own (not bound: the family alone), 1 the peer's (-ENOTCONN).
pub const SYS_NET_ADDR: u64 = 129;
/// `SYS_NET_OPTION(handle, option, set, value) -> value`: `set` 0 asks, 1 sets and answers 0. -EINVAL: no such option, or not for
/// this socket. -ENOTSUP: known, and not built.
pub const SYS_NET_OPTION: u64 = 130;
/// `SYS_NET_GROUP(handle, op, group, len) -> 0`: a [`NetGroup`]: 1 join, 2 leave. -EADDRINUSE: joined; -EADDRNOTAVAIL: not joined, or
/// no such interface.
pub const SYS_NET_GROUP: u64 = 131;
/// `SYS_NET_RESOLVE(name, name_len, out, count) -> how many`: the addresses of a name, the best first, port 0, at most `count`
/// written; the answer counts all. `localhost` asks nobody. -ENOENT: no such name; -ENODATA: it has no address; -ETIMEDOUT: no
/// server answered; -ENETUNREACH: no network; -EINVAL: not a name (a number is the caller's to read).
pub const SYS_NET_RESOLVE: u64 = 132;

/// [`NetAddr::family`]. 0 = no address.
pub const NET_V4: u16 = 4;
pub const NET_V6: u16 = 6;
pub const NET_STREAM: u64 = 1;
pub const NET_DATAGRAM: u64 = 2;
/// [`SYS_NET_SHUTDOWN`]; both = 3.
pub const NET_SHUT_READ: u64 = 1;
pub const NET_SHUT_WRITE: u64 = 2;
/// [`SYS_NET_ADDR`].
pub const NET_ADDR_OWN: u64 = 0;
pub const NET_ADDR_PEER: u64 = 1;
/// [`SYS_NET_GROUP`].
pub const NET_GROUP_JOIN: u64 = 1;
pub const NET_GROUP_LEAVE: u64 = 2;
/// [`NetMsg::flags`]: leave the bytes there; this once, as if [`FILE_FLAG_NOWAIT`] were on.
pub const NET_PEEK: u32 = 1;
pub const NET_NOWAIT: u32 = 2;
/// [`NetMsg::got`]: the datagram was longer than `len`, and the rest is gone.
pub const NET_CUT: u32 = 1;

/// An address and a port. Numbers are plain numbers; the address is in the order it is written.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetAddr {
    pub family: u16,
    pub port: u16,
    /// IPv6: the flow label; read, and given back as 0.
    pub flow: u32,
    /// IPv4: the first four.
    pub addr: [u8; 16],
    /// IPv6: the number of an interface ([`NET_IFACE_SELF`], [`NET_IFACE_WIRE`]), else 0.
    pub scope: u32,
    pub reserved: u32,
}
/// What a SEND sends and where a RECV puts it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetMsg {
    pub buf: u64,
    pub len: u64,
    pub flags: u32,
    pub got: u32,
    pub addr: NetAddr,
}
/// A group and the interface to hear it on: IPv4 by its address (0.0.0.0 = the kernel chooses), IPv6 by `scope`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetGroup {
    pub group: NetAddr,
    pub iface: NetAddr,
}
pub const NET_ADDR_LEN: usize = 32;
pub const NET_MSG_LEN: usize = 56;
pub const NET_GROUP_LEN: usize = 64;
/// The machine itself, and its network.
pub const NET_IFACE_SELF: u32 = 1;
pub const NET_IFACE_WIRE: u32 = 2;

/// The options of [`SYS_NET_OPTION`]. This one: the waiting error as a positive errno, 0 = none; asking takes it.
pub const NET_OPT_ERROR: u64 = 1;
/// [`NET_V4`], [`NET_V6`]; [`NET_STREAM`], [`NET_DATAGRAM`]; 0, 1. Only asked, as is the next.
pub const NET_OPT_FAMILY: u64 = 2;
pub const NET_OPT_KIND: u64 = 3;
pub const NET_OPT_LISTENING: u64 = 4;
/// Bytes that can be read now.
pub const NET_OPT_READABLE: u64 = 5;
/// Nanoseconds a call waits at most, then -EAGAIN (a connect: -EINPROGRESS); 0 = for ever.
pub const NET_OPT_READ_TIMEOUT: u64 = 6;
pub const NET_OPT_WRITE_TIMEOUT: u64 = 7;
pub const NET_OPT_NODELAY: u64 = 8;
/// Milliseconds the close of the last handle waits until all is sent; 0 = it resets; [`NET_LINGER_OFF`] = it does not wait.
pub const NET_OPT_LINGER: u64 = 9;
pub const NET_LINGER_OFF: u64 = 0xFFFF_FFFF;
/// 0, 1; seconds of silence before the first probe; the next two are not built.
pub const NET_OPT_KEEPALIVE: u64 = 10;
pub const NET_OPT_KEEP_IDLE: u64 = 11;
pub const NET_OPT_KEEP_EVERY: u64 = 12;
pub const NET_OPT_KEEP_COUNT: u64 = 13;
pub const NET_OPT_TTL_V4: u64 = 14;
pub const NET_OPT_HOPS_V6: u64 = 15;
/// 0: an IPv6 socket on `::` takes IPv4 too, as `::ffff:a.b.c.d`. Before bind only.
pub const NET_OPT_ONLY_V6: u64 = 16;
/// 0: sending to a broadcast address is -EACCES.
pub const NET_OPT_BROADCAST: u64 = 17;
pub const NET_OPT_GROUP_LOOP_V4: u64 = 18;
pub const NET_OPT_GROUP_TTL_V4: u64 = 19;
/// The interface's address as a number, 127.0.0.1 = 0x7F00_0001.
pub const NET_OPT_GROUP_IFACE_V4: u64 = 20;
pub const NET_OPT_GROUP_LOOP_V6: u64 = 21;
pub const NET_OPT_GROUP_HOPS_V6: u64 = 22;
pub const NET_OPT_GROUP_IFACE_V6: u64 = 23;
/// Datagrams: sockets that all have it may have one port.
pub const NET_OPT_SHARE_PORT: u64 = 24;
/// Buffer bytes; the kernel may choose another number.
pub const NET_OPT_RECV_SIZE: u64 = 25;
pub const NET_OPT_SEND_SIZE: u64 = 26;
/// Not built.
pub const NET_OPT_TOS_V4: u64 = 27;

/// The machine has no room for another handle of this kind.
pub const ENFILE: i64 = -23;
pub const ENOTSOCK: i64 = -88;
pub const EDESTADDRREQ: i64 = -89;
pub const EMSGSIZE: i64 = -90;
pub const EAFNOSUPPORT: i64 = -97;
pub const EADDRINUSE: i64 = -98;
pub const EADDRNOTAVAIL: i64 = -99;
pub const ENETDOWN: i64 = -100;
pub const ENETUNREACH: i64 = -101;
pub const ECONNABORTED: i64 = -103;
pub const EISCONN: i64 = -106;
pub const EHOSTUNREACH: i64 = -113;
pub const EALREADY: i64 = -114;

const _: () = assert!(core::mem::size_of::<NetAddr>() == NET_ADDR_LEN && core::mem::offset_of!(NetAddr, addr) == 8 && core::mem::offset_of!(NetAddr, scope) == 24);
const _: () = assert!(core::mem::size_of::<NetMsg>() == NET_MSG_LEN && core::mem::offset_of!(NetMsg, addr) == 24 && core::mem::size_of::<NetGroup>() == NET_GROUP_LEN);

// =================================================================================================
// CALLS — the calls from 82 on, for the machine check of this file against Rust's std and the C library.
// =================================================================================================

/// The number, the name, and the arguments in the order the kernel reads them.
pub const CALLS: &[(u64, &str, &[&str])] = &[
    (SYS_WAIT_PID, "SYS_WAIT_PID", &["pid", "out_ptr", "flags"]),
    (SYS_SPAWN_REQ, "SYS_SPAWN_REQ", &["req", "len"]),
    (SYS_PIPE, "SYS_PIPE", &["out"]),
    (SYS_STOP_HANDLE, "SYS_STOP_HANDLE", &[]),
    (SYS_STOP, "SYS_STOP", &["pid"]),
    (SYS_CONSOLE_SIZE, "SYS_CONSOLE_SIZE", &["handle"]),
    (SYS_POLL, "SYS_POLL", &["items", "count", "ns"]),
    (SYS_THREAD_PTR, "SYS_THREAD_PTR", &["op", "value"]),
    (SYS_THREAD_START, "SYS_THREAD_START", &["desc", "len"]),
    (SYS_FUTEX_WAIT_FOR, "SYS_FUTEX_WAIT_FOR", &["addr", "expected", "ns"]),
    (SYS_THREAD_DETACH, "SYS_THREAD_DETACH", &["handle"]),
    (SYS_QUERY_NUM, "SYS_QUERY_NUM", &["what"]),
    (SYS_MAP, "SYS_MAP", &["addr", "len", "prot"]),
    (SYS_UNMAP, "SYS_UNMAP", &["addr", "len"]),
    (SYS_PROTECT, "SYS_PROTECT", &["addr", "len", "prot"]),
    (SYS_MAP_FILE, "SYS_MAP_FILE", &["handle", "offset", "len", "prot"]),
    (SYS_HOST_NAME, "SYS_HOST_NAME", &["buf", "len"]),
    (SYS_FILE_OPEN, "SYS_FILE_OPEN", &["path", "path_len", "flags"]),
    (SYS_FILE_READ, "SYS_FILE_READ", &["handle", "buf", "len", "offset"]),
    (SYS_FILE_WRITE, "SYS_FILE_WRITE", &["handle", "buf", "len", "offset"]),
    (SYS_FILE_SEEK, "SYS_FILE_SEEK", &["handle", "offset", "whence"]),
    (SYS_FILE_STAT, "SYS_FILE_STAT", &["handle", "out", "len"]),
    (SYS_PATH_STAT, "SYS_PATH_STAT", &["path", "path_len", "out", "len"]),
    (SYS_FILE_SET_LEN, "SYS_FILE_SET_LEN", &["handle", "len"]),
    (SYS_FILE_SYNC, "SYS_FILE_SYNC", &["handle"]),
    (SYS_FILE_CLOSE, "SYS_FILE_CLOSE", &["handle"]),
    (SYS_FILE_DUP, "SYS_FILE_DUP", &["handle", "onto"]),
    (SYS_FILE_LIST, "SYS_FILE_LIST", &["handle", "buf", "len"]),
    (SYS_FOLDER_MAKE, "SYS_FOLDER_MAKE", &["path", "path_len"]),
    (SYS_FOLDER_REMOVE, "SYS_FOLDER_REMOVE", &["path", "path_len"]),
    (SYS_PATH_RENAME, "SYS_PATH_RENAME", &["from", "from_len", "to", "to_len"]),
    (SYS_PATH_REMOVE, "SYS_PATH_REMOVE", &["path", "path_len"]),
    (SYS_FOLDER_GET, "SYS_FOLDER_GET", &["buf", "len"]),
    (SYS_FOLDER_SET, "SYS_FOLDER_SET", &["path", "path_len"]),
    (SYS_START_INFO, "SYS_START_INFO", &["which", "buf", "len"]),
    (SYS_FILE_LOCK, "SYS_FILE_LOCK", &["handle", "op"]),
    (SYS_FILE_SET_TIMES, "SYS_FILE_SET_TIMES", &["handle", "times", "len"]),
    (SYS_FILE_FLAGS, "SYS_FILE_FLAGS", &["handle", "mask", "value"]),
    (SYS_NET_SOCKET, "SYS_NET_SOCKET", &["family", "kind"]),
    (SYS_NET_BIND, "SYS_NET_BIND", &["handle", "addr", "len"]),
    (SYS_NET_CONNECT, "SYS_NET_CONNECT", &["handle", "addr", "len"]),
    (SYS_NET_LISTEN, "SYS_NET_LISTEN", &["handle", "backlog"]),
    (SYS_NET_ACCEPT, "SYS_NET_ACCEPT", &["handle", "addr", "len"]),
    (SYS_NET_SEND, "SYS_NET_SEND", &["handle", "msg", "len"]),
    (SYS_NET_RECV, "SYS_NET_RECV", &["handle", "msg", "len"]),
    (SYS_NET_SHUTDOWN, "SYS_NET_SHUTDOWN", &["handle", "how"]),
    (SYS_NET_ADDR, "SYS_NET_ADDR", &["handle", "which", "out", "len"]),
    (SYS_NET_OPTION, "SYS_NET_OPTION", &["handle", "option", "set", "value"]),
    (SYS_NET_GROUP, "SYS_NET_GROUP", &["handle", "op", "group", "len"]),
    (SYS_NET_RESOLVE, "SYS_NET_RESOLVE", &["name", "name_len", "out", "count"]),
    (SYS_CONSOLE_SET_SIZE, "SYS_CONSOLE_SET_SIZE", &["pid", "size"]),
];
const _: () = {
    let mut i = 1;
    while i < CALLS.len() {
        assert!(CALLS[i - 1].0 < CALLS[i].0, "CALLS is in the order of the numbers, each once");
        i += 1;
    }
};
