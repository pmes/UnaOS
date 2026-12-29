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

//! PRTSCR — the screen capture: panel pixels to a PNG on the LOGGED-IN USER'S OWN DESKTOP
//! (SCRSHOT-DESKTOP below — `/home/<name>/Desktop` under CRISPY, the theme's own word), and
//! nowhere at all when nobody is logged in.
//!
//! Two ways in, one mechanism:
//!
//!  * the `screenshot` shell verb — arch-neutral, and the reason the mechanism is testable at all
//!    without a keyboard;
//!  * the **Print Screen key** (HID usage 0x46), which does not type a character and therefore has
//!    no representation in `pal::Event`. Its hook lives at the HID decoders' press edge and does
//!    exactly one thing: [`request`] sets a flag. The capture itself happens in [`service`], on the
//!    device-service pass, for the reason `holocron`'s call site states at length — a filesystem
//!    write issued from inside `service_ehci_hid()` would contend the xHCI storage loan *from
//!    inside the EHCI service pass* and hold the internal keyboard and trackpad hostage for its
//!    whole duration. A screenshot is seconds of work. It does not belong in an input pump.
//!
//! ## The panel is read WITHOUT the panel lock, and that is deliberate
//!
//! `video::mod`'s LOCKFIX rule forbids a bare blocking `WRITER.lock()` from anything preemptible or
//! masked. The sanctioned paint-path door is [`crate::video::panel_snapshot`], which hands back a
//! `FrameBuffer` — a `Copy` HANDLE (base address, length, geometry), not a guard. The lock is
//! released the instant the snapshot returns, and every pixel read afterwards is an ordinary
//! volatile load through that handle. So a capture that takes seconds holds nothing for any of them.
//!
//! What that costs is honest: the compositor may paint between two of our scanlines, so a capture
//! taken while the screen is moving can tear. For a screenshot that is cosmetic, and it is the right
//! trade — the alternative is a ~20 MiB frame copy taken under a lock the whole machine's paint path
//! needs, which is the WEDGE-8 shape this kernel spent three arcs eliminating.
//!
//! ## What the pixels are, and where that is decided
//!
//! [`FrameBuffer::read_pixel`](crate::video::FrameBuffer::read_pixel) is the format authority: it is
//! the documented inverse of `put_pixel` and returns `0x00RRGGBB` for `PixelFormat::Rgb` and
//! `PixelFormat::Bgr` alike, decoding from the `FrameBufferInfo` the firmware reported (UEFI GOP on
//! x86 — BGRx on the rMBP — or the VideoCore mailbox on the Pi). We do NOT assume a byte order; we
//! ask that function, and we refuse a layout it has no colour inverse for (`U8` greyscale averaging
//! is lossy and not invertible) rather than inventing one. PNG then stores plain RGB8 triples.
//!
//! ## Naming
//!
//! A Mac writes `Screenshot 2026-09-22 at 17.31.02.png`. We cannot: `fs/fat.rs:118` writes 8.3 short
//! names only, and every separator in that name is illegal here. The full argument, and the list of
//! what the FATLFN arc must add to earn it, is the block above [`clock_name`]; the rule is:
//!
//!  * **`MMDDHHMM.PNG`** — `09221731.PNG` — when the wall clock is set. Four zero-padded digit
//!    pairs, most-significant first, so a listing in name order is a listing in time order. The
//!    year and the seconds do not fit in eight characters and are dropped VISIBLY rather than
//!    packed into a cryptogram.
//!  * **`SCREEN0.PNG` .. `SCREEN99.PNG`**, first free index wins, when there is no clock this boot
//!    (the state of BOTH lanes today — measured, see that block) or when the clock name is already
//!    taken by a capture in the same minute. The wire says which, on the `-> capturing` line's
//!    `name_from=` field: `clock`, `clock-unset` or `clock-taken`.
//!
//! Both arms are **in the capture directory** (SCRSHOT-DESKTOP, next section — it was the volume
//! root until PRTSCR-HOME) and **never overwrite an existing capture**: each candidate is asked of
//! the filesystem and only a `NotFound` is taken. When all hundred ladder names are gone the verb
//! refuses and says so — it does not wrap around and clobber `SCREEN0.PNG`. Every name this module
//! mints is 8.3-clean, so none of them needs a long-name entry.
//!
//! ## SCRSHOT-DESKTOP — a capture belongs to A USER, and lands on that user's DESKTOP
//!
//! Two rulings, a week apart, and they answer two different questions. Both are live; neither
//! replaces the other.
//!
//!  * **WHOSE folder.** Peter, 2026-09-13: *"screenshots should be saved to a user's
//!    ~/Pictures/Screenshots"* (PRTSCR-HOME) — a consequence of R51, multi-user as a line. What it
//!    settled is that a capture has an OWNER, which makes the no-session case the load-bearing half
//!    and not an edge. Unchanged by what follows.
//!  * **WHICH folder.** Peter, 2026-09-22, **R60**: *"is screenshot working? mac saves to desktop,
//!    correct? we should too, on this pioneer crispy theme anyway."* The destination is
//!    `Desktop`, and — the half that is easy to miss — it is a property of the THEME, on the same
//!    argument R60 makes about key bindings in the same breath. A Windows-shaped theme is coming.
//!
//! ### The destination
//!
//! [`fs::users::whoami`](crate::fs::users::whoami) names the open session; [`home_of`] turns that
//! name into the user's home path — `crate::fs::users::home_of`, the accessor that already exists;
//! `/home/<name>`, the same path `ensure_home` creates on the EL0 FAT volume at first login. The
//! capture directory is that home plus ONE leaf, and the leaf is
//! [`crate::video::theme::CAPTURE_DIR`] — `Desktop` under CRISPY — so the resolved destination is
//! `/home/<name>/Desktop`. [`ensure_capture_dir`] creates any component that is absent, in order,
//! on the volume [`mount_capture_target`] settled on.
//!
//! **This module does not know the word `Desktop` and must not learn it.** It asks the theme table,
//! exactly as `video/wm.rs` asks that table what colour a title bar is. The second theme is one more
//! `const` there and no edit at all here; a literal in this file would be the hard-coding R60 names.
//! Every witness that reports the destination prints `theme=` beside it for the same reason — the
//! day two themes exist, `dir=/home/una/Desktop` alone does not say which table answered.
//!
//! Note which volume that is, because the two can differ and the difference is not a bug: the home
//! `ensure_home` makes lives on the EL0 volume, while a capture goes to the PRTSCR-VOL ladder's
//! answer — which on a read-only-boot bench is the operator's own USB stick. On that stick we create
//! the SAME shaped path under the SAME user name. That is the right answer for a carry-away medium
//! (it is still that user's screenshot, in that user's folder, on that user's disk) and the
//! `source=`/`serial=` fields on every verdict say which disk it was.
//!
//! ### ⚠ THE 8.3 QUESTION, ANSWERED FROM THE CODE THAT DECIDES IT — AND R60 RETIRED THE ALIAS
//!
//! **This FAT layer READS long file names and WRITES 8.3 only.** Both halves are load-bearing here:
//!
//!  * **Read** — PI-FS-3. `fs/fat.rs`'s `LfnBuf` accumulates the 0x0F-attribute VFAT component slots
//!    that precede a short entry, checksum-validates the run against the short name, and decodes it;
//!    `DirEntry::eq_name` (`fs/fat.rs:190`) then matches EITHER the long name or the 8.3 short name,
//!    ASCII-case-insensitively. So `locate_in_dir(home, "Desktop")` **does** find a folder a real
//!    VFAT driver created, spelled exactly as the user spelled it — a stick that already carries a
//!    `Desktop` made on a Mac is ADOPTED and nothing new is written.
//!  * **Write** — `fs/fat.rs:118` states it outright: *"this driver's create path writes 8.3 names
//!    only (VFAT LFN write is out of scope)"*. `format_83` (`fs/fat.rs:325`) is the decider: base
//!    `1..=8` characters, extension `0..=3`, each a legal short-name byte, or `None`. `create_dir`
//!    validates through it before it allocates anything (`fs/fat.rs:3562`), so a name it rejects
//!    comes back `FatError::Unsupported` and no cluster leaks.
//!
//! **`Desktop` is SEVEN characters, and that is the quiet gift in R60's destination.** PRTSCR-HOME
//! needed a two-spelling alias table because `"Screenshots"` is ELEVEN characters and `format_83`
//! returns `None` for it — the folder we looked up could never be the folder we created, so
//! `Screenshots` was written `SCRSHOTS` (visibly an abbreviation, never the truncation `SCREENSH`,
//! which reads as a damaged word). A seven-character leaf clears the base bound with a character to
//! spare, so:
//!
//! | what the user asked for | looked up as | created as | why |
//! |---|---|---|---|
//! | `Desktop` | `Desktop` | `DESKTOP` | 7 characters — a legal 8.3 base exactly as written. No alias, no second spelling. Stored uppercase because short names are; `format_83` upcases what it stores, and nothing in this module does. [`DIR_CAPTURE`] |
//!
//! **THE ALIAS TABLE IS GONE RATHER THAN RE-POINTED.** [`DIR_CAPTURE`] keeps the `(look up, create)`
//! pair type and puts `theme::CAPTURE_DIR` in BOTH fields, so there is exactly one place the
//! destination is written down and no second spelling that could drift from it. The 8.3 legality of
//! whatever a future theme puts there is not const-asserted — a compile error is not a red run —
//! but MEASURED on the wire every boot by [`dir_fixture`] (`legal83=`), whose go-red is to point
//! `CAPTURE_DIR` at a name `format_83` refuses. The decider's own verdict on that name reaches the
//! wire through [`dir_refused`] on any lane that has a session and a writable volume to reach it.
//!
//! **What the Mac does that we still cannot: the FILE name.** `Screenshot 2026-09-22 at 17.31.02.png`
//! needs VFAT LFN WRITE, which this driver does not have (the READ half is built — PI-FS-3 above).
//! The block above [`clock_name`] states what the FATLFN arc must add and what we do until it lands.
//!
//! ### ⚠ NO SESSION MEANS NO CAPTURE — and that is the answer, not a gap
//!
//! There is usually no logged-in user on these boards, and on an ordinary build there is not even
//! the machinery for one — `fs/users.rs` is `#[cfg(feature = "login")]` (`fs/mod.rs:105`), `login`
//! is not a default feature, and the login screen does not open at boot even when it is built
//! (SO43). Those are two different facts and the wire keeps them apart: [`WHY_NO_LOGIN`] for an
//! image with no user store, [`WHY_NO_SESSION`] for one that has it and nobody logged in.
//! Peter, 2026-09-13: *"do not hack screenshots to make it work right before multi-user is in."*
//!
//! So a capture with no session is **REFUSED** — [`Refusal::NoSession`], one bounded line naming the
//! reason, **zero bytes written**. Not the volume root, not a shared folder, not a temporary landing
//! place under a new name. The three things that refusal deliberately is NOT:
//!
//!  * it is not a fallback. A shared destination would make the feature LOOK finished on a machine
//!    where multi-user is not, and would have to be torn out and re-argued the moment sessions open;
//!  * it is not an error path. It is a first-class outcome with its own witness, its own reason
//!    token and its own fixture ([`dir_fixture`]), gone green from the boot it ships on;
//!  * it is not deferred work. The code is complete and correct as written; what it waits for is a
//!    session to exist, and nothing here changes when one does.
//!
//! **The refusal is checked FIRST**, before the panel and before the volume — see [`Job::begin`].
//! A capture that can never belong to anyone must not spin up the PRTSCR-VOL ladder, must not choose
//! a name, and must not create a directory entry, so the check that guarantees all three sits ahead
//! of all three. On a no-session boot a capture therefore costs one lock and one line.
//!
//! ## Where a capture may land — PRTSCR-VOL, the two-rung target ladder
//!
//! A capture wants "a writable FAT volume the operator can carry away", which is NOT the same
//! question `mount_program_source` answers ("the volume this system is bound to"). On a machine
//! whose boot medium is read-only by policy — the 2012 rMBP boots from the internal SD reader,
//! which SDHC-4c mounts read-only outside the reserved flight-recorder extent — the two answers
//! permanently diverge: flight-3 proved that `program_source()` under a `BM_SUBSTITUTED` verdict
//! returns the Sdhc handle on every call, and FRGUARD's `default_writable()` vetoes the global slot
//! under that same verdict, so a capture that only ever consults the program source waits for a
//! writable volume that CANNOT arrive on that bench. [`mount_capture_target`] is the fix:
//!
//!  1. **The program source**, when it admits writes — every boot whose program volume is writable
//!     (QEMU `test-fat`, a stick-booted x86 machine, the Pi's microSD) behaves exactly as before.
//!  2. **The dedicated USB mass-storage handle** (`BlockSource::Usb`), when rung 1 is read-only or
//!     absent. `publish_usb_geometry` populates it on EVERY stick arrival, boot-time or hot-plug
//!     (Boot AI-2 proved hot-plug reaches the FAT layer on metal), and its read/write paths bypass
//!     the backend selector entirely. Crucially this does NOT weaken FRGUARD: the refusal FRGUARD
//!     exists for is a write aimed at the BOOT VOLUME silently landing on whatever claimed the
//!     global slot. This rung aims at the stick BY NAME — the operator's own carry-away medium,
//!     which is exactly where a screenshot belongs — and the global slot's veto stands untouched.
//!
//! Which rung won, and WHICH DISK it landed on, is on the wire: `:: PRTSCR-VOL: … -> MOUNTED ::`
//! per mount, `:: PRTSCR-VOL: rung=none rung1=… rung2=… -> NO TARGET ::` when both decline, and
//! `source=`/`serial=` on every verdict that follows. See the PRTSCR-VOL block at this file's TAIL
//! for why the pair (handle, `BS_VolID`) and not the handle alone: since USBREG the `usb` handle is
//! REGISTRY ENTRY 0 (`USB_DISKS[0]`) — a socket a retraction empties and the next arrival refills.
//!
//! ## One capture at a time, and the wire names every state (PRTSCR2)
//!
//! A capture is seconds of work — on the Orin, 1920x1200 encodes and writes 6.9 MB over USB BOT in
//! ~7.9 s (render3b, `[pstrip] gapmax=7894ms`) — and the FAT write is crash-consistent in exactly
//! one direction: `write_grow` publishes the directory entry's size LAST (`fs/fat.rs`, "SAFE
//! ORDER"), so a boot cut mid-write leaves the entry `create_in_dir` made at its original 0 bytes.
//! That 0-byte `SCREEN<n>.PNG` is therefore not a mystery file but the interrupted-write signature,
//! and this module's job is to make sure the wire has already NAMED that file before the entry can
//! exist. Three rules follow:
//!
//!  * **`capture` announces before it commits.** The `-> capturing` line prints after the name is
//!    chosen and before a pixel is read, so every capture the wire sees ends in exactly one of
//!    `-> OK`, a `— capture skipped` refusal, or nothing after `-> capturing` — and the last one
//!    means the boot ended inside the capture, which the operator can then read off the log.
//!  * **One capture at a time.** [`IN_FLIGHT`] is taken at the door of [`capture`] and released on
//!    every exit path. The Print Screen key and the `screenshot` verb reach `capture` from different
//!    tasks (the device-service pass and the console), and `next_free_name` -> `create_in_dir`
//!    cannot de-duplicate across two concurrent callers — both would choose the same free index.
//!    A caller that finds the door taken gets [`Refusal::InFlight`], a named refusal on the wire.
//!  * **A press during a capture is deferred, not dropped.** The xHCI event ring is drained by the
//!    same `drain_event_ring_once` whether `poll_events` or the synchronous BOT pump is running, so
//!    the keyboard's press edge is decoded — and [`request`] runs — from INSIDE the storage write of
//!    the capture already in flight. [`service`] cleared [`PENDING`] before starting that capture,
//!    so the press re-arms it and the next service pass runs the second capture. Should `service`
//!    itself ever meet the door taken (a verb capture on the console task), it re-arms `PENDING`
//!    and says so once; the request is serviced when the door opens.
//!
//! ## PRTSCR-ASYNC — the capture is SLICED, so the machine is never wedged for it (SR2)
//!
//! Everything above was true and the machine still died for the duration. `service()` ran the whole
//! encode-and-write as ONE call from inside the device-service pass, and that pass is also the pass
//! that polls the keyboard and the trackpad: **70 s on the 2012 rMBP** (15.5 MB at ~220 KB/s, with
//! `[deadman] pmp=0` throughout), **6–9 s on the Orin** at 1920x1200. Peter, at the glass on
//! render7: *"3 presses in a row didn't do 3"* — and the census agreed, 8 armed / 7 OK / 1 silent.
//! The deferral above cannot fire for a press the input pump never gets to decode.
//!
//! So the capture is now a **state machine that runs in bounded slices**, and `service()` advances
//! it by one slice per pass:
//!
//!  * [`Job::begin`] does the cheap refusals, chooses the name, prints `-> capturing`, and builds
//!    the encoder. Everything that could refuse still refuses before a pixel is read — and the
//!    volume it settles on is [`mount_capture_target`]'s, the PRTSCR-VOL ladder above, NOT
//!    `mount_program_source`: slicing must not quietly re-narrow the target back to rung 1 and
//!    strand the rMBP's read-only boot medium all over again.
//!  * [`Phase::Stream`] (SHOTZIP) is one unit loop: write a waiting piece in [`SLICE_WRITE`] slices
//!    (**in order**, from offset 0 upward, so the medium always holds a valid PREFIX), else cut the
//!    next piece out of the compressing encoder (header, IDAT chunks of <= 64 KiB, IEND), else push
//!    [`SLICE_ROWS`] scanlines until a chunk is ready. Nothing the size of the image is held.
//!  * [`Job::slice`] runs those units until [`slice_budget`] cycles have been spent, then returns.
//!    The budget is a fraction of the arch's own `hw_wait_budget()`, so it is a DURATION on every
//!    board (~31 ms on x86, ~37 ms on QEMU virt, ~43 ms on the Pi, ~75 ms on the Orin) without this
//!    module learning any board's clock rate.
//!
//! **No lock is held across a slice.** The open job lives in [`JOB`], a `crate::sync::Mutex<Option<Job>>`
//! that is locked exactly twice per slice — once to move the job out, once to move it back — and
//! never while a pixel is read or a byte written. The FAT/BOT layer takes and releases its own loan
//! inside each `write_grow` exactly as it did for the single big write.
//!
//! **What changed for the operator, precisely.** A press that lands during an open capture prints
//! the named [`Refusal::InFlight`] line (once per episode) **and stays armed**, so it runs as the
//! next capture the moment the open one reaches its verdict: three presses in a row now make three
//! files, with the collapse — when two presses land inside one slice window — named on the wire
//! instead of silent. Progress is `:: PRTSCR: slice n=… bytes=…/… ::`, capped at
//! [`SLICE_LINES_MAX`] lines per capture so a 484-slice rMBP write does not become 484 lines.
//!
//! **The interrupted-write signature moves, and this is the one thing a reader must relearn.**
//! `write_grow` publishes the directory size last *per call*, and there are now many calls, so a
//! boot cut mid-capture no longer leaves `SCREEN<n>.PNG` at 0 bytes — it leaves it at the last
//! slice boundary the volume accepted, a truncated PNG with a valid header and no `IEND`. The
//! `-> capturing` line still states the RESERVED length, so `size < reserved` and a missing verdict
//! line are together the interrupted-write signature. A 0-byte file still means the cut landed
//! before the first slice.
//!
//! **`capture()` itself is still synchronous** — it is the same state machine driven to completion
//! in a loop, so the `screenshot` verb and PRTSCR-ST get byte-identical behaviour and the same wire.
//! Only the Print Screen path, whose driver is the input pump, is sliced.
//!
//! ## The volume may leave while the capture is still writing — PRTSCR-ASYNC/UNPLUG
//!
//! Slicing turns a hypothetical into a routine one: a capture that used to own the machine for one
//! uninterruptible write now spans seconds of passes during which the operator can pull the stick,
//! and rung 2 of the ladder above aims at exactly the medium most likely to be pulled.
//!
//! **What happened before this section existed** (the honest one-sentence answer, and it is not "it
//! faults"): nothing dangled and nothing paniced — `drivers/block.rs`'s USB-UNPLUG retraction clears
//! its USBREG entry, every block entry point re-reads the registry through `info()` / `usb_info()`
//! on EVERY call and geometry-bounds the LBA against that fresh snapshot, so the next `write_grow`
//! failed honestly with `BlockError::NotReady` and PRTSCR reported it as the GENERIC
//! `Refusal::Fat("write", …)` line, which names a FAT errno and never names the disconnection.
//!
//! Two things were wrong with that. The refusal was unreadable — an operator who pulled a stick got
//! a `write failed -EIO` and had to infer the cause — and, worse, the honest failure is only
//! guaranteed while the handle stays EMPTY. A retract followed by a replug (or a different stick on
//! a recycled xHCI slot) refills that USBREG entry with a DIFFERENT disk, and the by-value `FatFs`
//! this job parked between slices still holds the old volume's LBAs. The next `write_grow` would
//! then be geometry-bounds-checked against the new disk and pass — a write through a stale handle,
//! onto a stranger's filesystem. That is the case slicing creates and the one this refuses.
//!
//! **The probe, and which of rung 2's facts it uses.** Both of them, because they answer different
//! halves. [`Job`] records, at `begin`, whether this mount is USB-backed at all, plus
//! `block::usb_publish_gen()` — the generation `publish_usb_geometry` bumps on EVERY arrival. Before
//! each volume-touching step (`create_in_dir`, and every `write_grow`) a USB-backed job requires
//! **`block::usb_info().is_some()`** — the geometry publish is still standing, so the stick did not
//! merely leave — **and the generation to be unchanged** — so no arrival has replaced it. Either
//! test failing is [`Refusal::Vanished`], a named line carrying the byte count reached, and the
//! write is NOT issued: the stale handle is never written through. A capture that is not USB-backed
//! (the Pi's microSD, QEMU's `test-fat` image) skips the probe entirely and costs nothing.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::sync::Mutex;
use unaos_boot_info::PixelFormat;

use crate::fs::fat::{BlockSource, FatError, FatFs};
use crate::fs::pathauth::{Actor, Ended, JobEnd};
use crate::video::FrameBuffer;
use crate::video::png::{PngEncoder, PngError};

/// Highest capture index. `SCREEN99.PNG` is 11 characters — still 8.3, still no long-name entry.
const MAX_CAPTURES: u32 = 100;

/// How many times a FAT operation may answer `Busy` before we give up on it.
///
/// `Busy` is the block layer refusing to WAIT for a loan it could not take instantly — under
/// WEDGE-8 that is the fix working, not a fault (`drivers/block.rs`'s note: "a NORMAL, RETRYABLE
/// outcome — not a wedge verdict"; `docs/dev/OS/07_USB_STORAGE/usb_xhci.md` §32.3). So it is
/// retried with bounded patience exactly as `fs::fat`'s own RMW wrappers retry it, and only a
/// budget that actually expires becomes `-EAGAIN` for the operator.
const BUSY_ATTEMPTS: u32 = 64;

/// PRTSCR-ASYNC — how long one slice may run, as a DIVISOR of the arch's hardware-wait budget.
///
/// `arch::hw_wait_budget()` is the one wall-clock quantity both arches already express in
/// `now_cycles()` units — an honest `tsc_hz * 2 s` on x86 once the APIC calibration lands, and a
/// CNTFRQ-derived 2.4 s / 2.78 s / 4.8 s on QEMU virt / the Pi 4 / the Orin. Dividing it is how this
/// module gets a duration on a board whose clock rate it does not know: 2 s / 64 ≈ 31 ms on x86,
/// ~37 ms on virt, ~43 ms on the Pi, ~75 ms on the Orin. All comfortably inside a human's
/// input-latency floor, and all bounded — which is the whole property SR2 asks for.
const SLICE_BUDGET_DIV: u64 = 64;

/// PRTSCR-ASYNC — scanlines encoded between two budget checks. A row is `width` volatile loads and
/// an `extend_from_slice`; 64 of them at 1920 px is ~123k loads, well under a millisecond, so the
/// granularity costs nothing and the budget check does not dominate.
const SLICE_ROWS: u32 = 64;

/// PRTSCR-ASYNC — bytes handed to `write_grow` per call, and therefore the LONGEST uninterruptible
/// span of a capture: a `write_grow` cannot be preempted from outside, so this constant IS the
/// worst-case wedge. 32 KiB is ~145 ms on the rMBP's measured 220 KB/s and ~37 ms on the Orin's
/// 870 KB/s — against 70 s and 7.9 s for the single write it replaces.
///
/// It is not smaller because each call re-walks the file's cluster chain (CHAINGROW gave that walk a
/// FAT-sector cache precisely for windowed writers like this one, so a 15.5 MB file costs ~4 sector
/// reads per call — ~1900 extra reads over the whole capture, ~1–2% of a 70 s write). Halving the
/// slice doubles that overhead to buy 70 ms; this is the knee.
const SLICE_WRITE: usize = 32 * 1024;

/// PRTSCR-ASYNC — how many `slice` progress lines one capture may print. The rMBP's 15.5 MB capture
/// is ~484 slices; the wire is evidence, not a progress bar, so it gets the opening ones (which is
/// where a capture that dies early dies) and the verdict line carries the total.
const SLICE_LINES_MAX: u32 = 8;

/// PRTSCR — a capture has been asked for and not yet performed. Set by [`request`] (from the HID
/// decoders' press edge, where nothing may block), cleared by [`service`] (on the device-service
/// pass, where I/O is legal).
///
/// A plain flag, not a counter: holding Print Screen down through a capture that takes seconds
/// should produce one file, not a queue of them. Extra presses during a capture collapse into the
/// single pending request, and [`REQUESTS`] records how many arrived so the collapse is visible
/// rather than silent.
static PENDING: AtomicBool = AtomicBool::new(false);

/// PRTSCR — total Print Screen press edges seen, whether or not each produced a file. The
/// denominator for [`CAPTURES`]: "the key was pressed and nothing appeared" and "the key never
/// arrived" are different failures and a census that cannot tell them apart is worthless on metal.
static REQUESTS: AtomicU32 = AtomicU32::new(0);

/// PRTSCR — captures that reached a written file.
static CAPTURES: AtomicU32 = AtomicU32::new(0);

/// PRTSCR — capture attempts that ended in a refusal (no volume, read-only, full, I/O).
static REFUSALS: AtomicU32 = AtomicU32::new(0);

/// PRTSCR2 — the capture door: `true` while a [`capture`] is running on ANY task. Taken by
/// compare-exchange at the top of `capture`, released on every exit path (one release site, after
/// the inner body returns). See the module note: two callers past `next_free_name` at once would
/// both take the same free index and `create_in_dir` would make two entries with one name.
static IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// PRTSCR2 — `service` has already said "deferred: capture in flight" for the request it is
/// holding. One line per deferral episode, not one per 250 ms sweep: cleared whenever a capture
/// reaches a verdict through `service`.
static DEFERRED_SAID: AtomicBool = AtomicBool::new(false);

/// PRTSCR-ASYNC — a sliced capture is OPEN: [`JOB`] holds it (or a task is between two of its
/// slices, holding it on the stack), and [`IN_FLIGHT`] is held on its behalf until it reaches a
/// verdict. Read on the idle path so `service` can stay two relaxed loads when nothing is happening.
static SLICING: AtomicBool = AtomicBool::new(false);

/// PRTSCR-ASYNC — the open capture, parked between slices.
///
/// The lock is taken EXACTLY twice per slice — once to move the job out, once to move it back — and
/// never across a pixel read, an encode, or a write. That is deliberate and is the rule this arc was
/// briefed against: a lock held across a slice would reinvent the wedge one layer down. The moves
/// are moves of a `String`, a `Vec` and a `FatFs`; nothing is copied.
static JOB: Mutex<Option<Job>> = Mutex::new(None);

/// SHOTREGION — the armed capture's kind (0 panel, 1 region, 2 window) and rectangle. Written by [`request_rect`] / [`set_rect`], consumed by `Job::begin` through [`take_rect`].
static RECT_KIND: AtomicU32 = AtomicU32::new(0);
static RECT_X: AtomicU32 = AtomicU32::new(0);
static RECT_Y: AtomicU32 = AtomicU32::new(0);
static RECT_W: AtomicU32 = AtomicU32::new(0);
static RECT_H: AtomicU32 = AtomicU32::new(0);

/// SHOTREGION — name of a kind code, for the witness.
fn kind_name(k: u32) -> &'static str { match k { 1 => "region", 2 => "window", _ => "panel" } }

/// SHOTREGION — record the rectangle the next capture takes (no request armed). `kind` 1 = region, 2 = window.
pub fn set_rect(kind: u32, x: u32, y: u32, w: u32, h: u32) {
    RECT_X.store(x, Ordering::Relaxed);
    RECT_Y.store(y, Ordering::Relaxed);
    RECT_W.store(w, Ordering::Relaxed);
    RECT_H.store(h, Ordering::Relaxed);
    RECT_KIND.store(kind, Ordering::Release);
}

/// SHOTREGION — the selection's key hook: arm a capture of one rectangle. Same cost as [`request`] (stores only); the slice machine in [`service`] does the work.
pub fn request_rect(kind: u32, x: u32, y: u32, w: u32, h: u32) {
    ASKED_BY.store(person(), Ordering::Relaxed);
    set_rect(kind, x, y, w, h);
    REQUESTS.fetch_add(1, Ordering::Relaxed);
    PENDING.store(true, Ordering::Relaxed); owe(); // QUEUESLEEP2 (B557): the pump's one-load door opens AFTER the request is visible (same-line fold)
}

/// SHOTREGION — drop an armed rectangle and its request (a refusal that came before `Job::begin` took it).
pub fn disarm() {
    RECT_KIND.store(0, Ordering::Release);
    PENDING.store(false, Ordering::Relaxed);
}

/// SHOTREGION — consume the armed rectangle, clamped to a `pw x ph` panel: `(kind, x, y, w, h)`. A kind-0 or fully-clipped rectangle is the whole panel. A rect kind also clears [`PENDING`], so the synchronous `capture()` that takes it does not leave a second, panel-sized request behind.
fn take_rect(pw: u32, ph: u32) -> (u32, u32, u32, u32, u32) {
    let k = RECT_KIND.swap(0, Ordering::AcqRel);
    if k == 0 {
        return (0, 0, 0, pw, ph);
    }
    PENDING.store(false, Ordering::Relaxed);
    let (x, y) = (RECT_X.load(Ordering::Relaxed), RECT_Y.load(Ordering::Relaxed));
    if x >= pw || y >= ph {
        return (0, 0, 0, pw, ph);
    }
    let w = RECT_W.load(Ordering::Relaxed).min(pw - x);
    let h = RECT_H.load(Ordering::Relaxed).min(ph - y);
    if w == 0 || h == 0 {
        return (0, 0, 0, pw, ph);
    }
    (k, x, y, w, h)
}

/// SHOTREGION M3 — the Mac's name (PRTSCR4) when the clock is set and the name is free, else the `SHOT<n>.PNG` ladder. Never overwrites.
fn shot_name(fs: &FatFs, dir: u32) -> Result<String, Refusal> {
    let free = |name: &str| -> Result<bool, Refusal> {
        match busy_retry(|| match fs.locate_in_dir(dir, name) {
            Ok(hit) => Ok(Some(hit)),
            Err(FatError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }) {
            Ok(None) => Ok(true),
            Ok(Some(_)) => Ok(false),
            Err(e) => Err(Refusal::Fat(vol_id(fs), "capture directory lookup", e)),
        }
    };
    if let Some(name) = shot_clock_name() {
        if free(&name)? {
            return Ok(name);
        }
    }
    for n in 0..MAX_CAPTURES {
        let name = alloc::format!("SHOT{}.PNG", n);
        if free(&name)? {
            return Ok(name);
        }
    }
    Err(Refusal::AllTaken(vol_id(fs)))
}

/// SHOTREGION M3 — the clock arm of [`shot_name`]: `None` until the clock is set. PRTSCR4 (B493): the Mac's own name
/// (`Screenshot <date> at <time>.png`, [`mac_name`]) as the whole-panel capture has — a region is a screenshot too; the
/// `SHOT-hhmmss.PNG` stamp is retired.
fn shot_clock_name() -> Option<String> {
    clock_name()
}

/// PRTSCR — `(requests, captures, refusals)`.
pub fn census() -> (u32, u32, u32) {
    (
        REQUESTS.load(Ordering::Relaxed),
        CAPTURES.load(Ordering::Relaxed),
        REFUSALS.load(Ordering::Relaxed),
    )
}

/// PRTSCR — **the key hook, and the whole of what runs in the input pump.**
///
/// Called from both HID decoders on the Print Screen press EDGE. One relaxed store and one relaxed
/// increment: no allocation, no lock, no I/O, no print beyond the single witness line the caller
/// emits. Everything a screenshot actually costs happens later, in [`service`].
pub fn request() {
    ASKED_BY.store(person(), Ordering::Relaxed);
    RECT_KIND.store(0, Ordering::Relaxed); // SHOTREGION: a plain Print Screen is the whole panel
    REQUESTS.fetch_add(1, Ordering::Relaxed);
    PENDING.store(true, Ordering::Relaxed); owe(); // QUEUESLEEP2 (B557): the pump's one-load door opens AFTER the request is visible (same-line fold)
}

/// PRTSCR — advance the capture by one bounded slice, opening one first if a request is armed.
/// Call from a device-service pass: task context, interrupts enabled, no driver lock held.
///
/// **PRTSCR-ASYNC: this call is bounded** ([`slice_budget`], ~31–75 ms depending on the board) and
/// returns so its caller can poll the keyboard again. It used to run the whole encode-and-write —
/// 6–9 s on the Orin, 70 s on the rMBP — from inside the pass that services input, which is SR2.
///
/// Costs ONE relaxed load per call when idle (QUEUESLEEP2 B557: [`OWED`], file tail; it was three after PRTSCR-HOME's
/// [`dir_fixture`] latch plus an AcqRel swap in `defer_fast`), which is why it can still sit unconditionally beside `fat::probe_once()`
/// at every storage-ready pass this kernel carries.
pub fn service() { if !OWED.load(Ordering::Relaxed) { return; } if capture_post() { return; } service_owed() } fn service_owed() { // QUEUESLEEP2 (B557): the idle pump pays ONE relaxed load; the old body is `service_owed` (same-line fold, no line below moves)
    // PRTSCR-HOME: the destination fixture, once per boot. It is here rather than behind a knob
    // because the no-session refusal it measures is what EVERY board does today — a gate that only
    // runs when someone remembers a knob would never have measured the ordinary case even once.
    // One relaxed load per pass after the first; see `dir_fixture` for both arms and their go-reds.
    dir_fixture();
    if !PENDING.load(Ordering::Relaxed) && !SLICING.load(Ordering::Relaxed) {
        settle(); return; // QUEUESLEEP2 (B557): nothing pending, nothing slicing, the fixture registered -> close the door (re-checked inside)
    }

    // (a) A capture is already open. Advance it by one slice and hand the machine back.
    if SLICING.load(Ordering::Relaxed) {
        // PRTSCR-ASYNC: a press that landed inside this capture. It is NAMED — once per episode,
        // not once per pass — and left armed, so it becomes the next capture rather than a silent
        // collapse. This is the line that was structurally unreachable before slicing: the input
        // pump could not decode the press at all while the write owned the pass.
        if PENDING.load(Ordering::Relaxed) && !DEFERRED_SAID.swap(true, Ordering::Relaxed) {
            refuse(Refusal::InFlight); // B70: counted AND named — the census's `refused` used to read 0 on a boot that printed this refusal
        }
        let open = { JOB.lock().take() };
        let mut job = match open {
            Some(job) => job,
            // Another task is between two slices of this same capture, holding it on its stack.
            None => return,
        };
        match job.slice() {
            Ok(None) => *JOB.lock() = Some(job),
            Ok(Some(shot)) => finish(Ok(shot)),
            Err(why) => finish(Err(why)),
        }
        return;
    }

    // (b) Nothing open and a request is armed: open one.
    //
    // Clear BEFORE the work, not after: a press that lands mid-capture should arm the NEXT one
    // rather than be swallowed by our own clear. (On the Orin that press is decoded from INSIDE
    // this capture's own storage write — see the module note — and this clear-first order is
    // what makes it a second capture instead of a lost one.)
    PENDING.store(false, Ordering::Relaxed);
    if IN_FLIGHT
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        // PRTSCR2: the door is held by another task's synchronous capture (the `screenshot` verb).
        // Not a refusal of the request — it is re-armed and opens on the first pass after the door
        // opens. Said once per episode so a 7 s verb capture does not print 28 copies of the line.
        PENDING.store(true, Ordering::Relaxed);
        if !DEFERRED_SAID.swap(true, Ordering::Relaxed) {
            refuse(Refusal::InFlight); // B70: counted AND named — the census's `refused` used to read 0 on a boot that printed this refusal
        }
        return;
    }
    match begin_as(Actor::person(), ASKED_BY.load(Ordering::Relaxed)) {
        Ok(job) => {
            SLICING.store(true, Ordering::Release); // before the job is parked: a logout that finds no job must see that one is open
            *JOB.lock() = Some(job);
        }
        // Every cheap refusal (no panel, no volume, read-only, all names taken, allocator) still
        // arrives here, before a pixel is read — `begin` kept that order, and kept the PRTSCR-VOL
        // ladder that decides which volume is being refused about.
        Err(why) => finish(Err(why)),
    }
}

/// PRTSCR-ASYNC — release the door and print the one verdict line a `-> capturing` is owed.
///
/// The single exit for the sliced path, so `SLICING` and `IN_FLIGHT` cannot be left set by a branch
/// that forgot them — the PRTSCR2 "released on every exit path" rule, now that there are more exits.
/// B70 — a refusal the KEYSTROKE path raises: counted, then reported, in that order and in one place.
/// `finish`'s `Err` arm counts too; the selftest arms below call `.report()` directly on purpose
/// (they are not requests, and counting them would skew the `census()` triple asymmetrically).
fn refuse(why: Refusal) {
    REFUSALS.fetch_add(1, Ordering::Relaxed);
    why.report();
}

fn finish(verdict: Result<Shot, Refusal>) {
    END.free();
    SLICING.store(false, Ordering::Relaxed);
    IN_FLIGHT.store(false, Ordering::Release);
    DEFERRED_SAID.store(false, Ordering::Relaxed);
    match verdict {
        Ok(shot) => {
            CAPTURES.fetch_add(1, Ordering::Relaxed);
            shot.report_ok();
            announce(&shot); // PRTSCR4 (B493): EVERY user capture says where it went — the whole panel too (it was silent; flight 26)
        }
        Err(why) => {
            REFUSALS.fetch_add(1, Ordering::Relaxed);
            why.report();
            #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
            if let Refusal::NotYours(w) = &why {
                let _ = crate::video::postbox::post_full(b"system", pathauth_core::SHOT_NOT_SAVED.as_bytes(), alloc::format!("{}.", w).as_bytes(), b"", crate::video::postbox::ACT_NONE, &[]);
            }
        }
    }
}

// ── QUARRYPRINCIPAL C6 (LEDGER SR10298): a logout ends the person's capture first ──
// As `video/export.rs`: the mark is the closing session's generation. A capture is parked in JOB, or on a task's stack for
// one slice (or, for the `screenshot` line, to its end); there it sees the mark at its next slice and abandons itself.

/// Its holder is the session of the person whose capture holds the door.
static END: JobEnd = JobEnd::new();

/// [`Job::begin`] with the door named for its holder first, so a logout knows whose capture it waits for.
fn begin_as(who: Result<Actor, crate::fs::pathauth::Refused>, asked: u32) -> Result<Job, Refusal> {
    let who = who.map_err(|w| Refusal::NoSession(w.word()))?;
    crate::fs::pathauth::on_logout(at_logout);
    END.hold(&who);
    if END.stops(&who) {
        return Err(Refusal::LoggedOut);
    }
    Job::begin(who, asked)
}

/// This module's step of a logout.
fn at_logout(s: crate::fs::pathauth::Logout) -> Option<&'static pathauth_core::Notice> {
    let crate::fs::pathauth::Logout::Stop(login, dl) = s else { return None };
    Some(match end_for_logout(login, dl)? {
        Ended::NoFile => &pathauth_core::SHOT_STOPPED,
        Ended::Removed => &pathauth_core::SHOT_REMOVED,
        Ended::Kept => &pathauth_core::SHOT_KEPT,
    })
}

/// The logout of generation `login` ends that session's capture, waiting to `dl` (`arch::ms`). `None`: there was none, or it
/// finished. Past the bound the unfinished file is kept.
fn end_for_logout(login: u32, dl: u64) -> Option<Ended> {
    let t0 = crate::arch::ms();
    END.begin(login);
    let end = loop {
        if SLICING.load(Ordering::Acquire) {
            let mine = JOB.lock().take_if(|j| j.who.session() == Some(login));
            if let Some(mut job) = mine {
                let end = job.abandon();
                finish(Err(Refusal::LoggedOut));
                break Some(end);
            }
        }
        let open = SLICING.load(Ordering::Acquire) || IN_FLIGHT.load(Ordering::Acquire);
        if !open || !END.held_by(login) {
            break END.outcome(login);
        }
        if crate::arch::ms() >= dl {
            if let Some(end) = END.late(login) {
                break Some(end);
            }
        }
        crate::arch::sched::yield_now();
    };
    if let Some(e) = end {
        serial_println!("[prtscr] capture ended by logout outcome={:?} wait_ms={}", e, crate::arch::ms().saturating_sub(t0));
    }
    end
}

/// A capture that landed: what was written, where, and how big.
pub struct Shot {
    /// Who asked for it (`postbox::person` at the press), for [`announce`].
    pub who: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    /// PRTSCR-VOL — WHICH volume the file landed on. See [`VolId`] at this file's tail.
    pub vol: VolId,
    /// PRTSCR-HOME — the capture directory as it is spelled ON DISK (e.g.
    /// `HOME/UNA/PICTURES/SCRSHOTS`), for the verdict line's `dir=` field.
    pub dir: String,
    /// PRTSCR-HOME — that directory's first cluster, so a reader (PRTSCR-ST) can find the file
    /// again without re-walking the path.
    pub dir_cluster: u32,
    /// SHOTZIP — IDAT chunks streamed (the verdict's `chunks=`).
    pub chunks: u32,
    /// SHOTREGION — 0 panel, 1 region, 2 window; with the rectangle's origin (`width`x`height` is its size).
    pub kind: u32,
    pub rx: u32,
    pub ry: u32,
    /// PRTSCR4 (B493) — the file as the mount table spells it (`/home/una/Desktop/<name>`), for [`announce`].
    pub path: String,
}

/// Why a capture did not happen. Every variant carries what it inspected, not just what was
/// missing — the WINX-8 refusal discipline.
pub enum Refusal {
    /// PRTSCR-HOME — **there is no user to save this capture for.** The reason token says which of
    /// the three shapes it is: `no-session` (nobody is logged in — the ordinary case on every board
    /// until SO43's login screen opens at boot), `unknown-user` (a session names a user the store
    /// has no row for), `bad-home` (the row's home path is not one this FAT layer can walk).
    ///
    /// A first-class outcome, not an error path: nothing is written, no name is chosen, no volume is
    /// touched, and the wire says so in one line. See the module note's NO SESSION section for why
    /// this is a refusal and not a shared-folder fallback.
    NoSession(&'static str),
    /// No framebuffer attached, or the panel lock was contended while masked.
    NoPanel,
    /// The panel's pixel layout has no colour inverse (`U8` greyscale, or an unknown format).
    NoFormat(PixelFormat),
    /// Nothing mounted on the program-source handle NOR the dedicated USB handle.
    NoVolume(FatError),
    /// The program-source volume mounted and refuses writes — `(target, label, reason)` — and the
    /// USB rung of the ladder had no writable volume to offer either.
    ReadOnly(VolId, String, &'static str),
    /// `SCREEN0.PNG` .. `SCREEN99.PNG` are all taken **on that volume**. We do not overwrite.
    AllTaken(VolId),
    /// The PNG encoder declined, with the geometry it declined for. The only post-mount refusal
    /// that carries no [`VolId`], and deliberately: it is a fact about the allocator and the panel
    /// geometry, and no volume was touched to reach it.
    Encode(PngError, u32, u32, usize),
    /// A FAT operation failed: `(target, what we were doing, the error)`.
    Fat(VolId, &'static str, FatError),
    /// The write was accepted but short: `(target, name, written, wanted)`.
    Short(VolId, String, usize, usize),
    /// QUARRYPRINCIPAL C6 (SR10298): the volume refused the person: why, as a clause.
    NotYours(&'static str),
    /// The session this capture belongs to was logged out while it ran.
    LoggedOut,
    /// PRTSCR2 — another task's capture holds the door ([`IN_FLIGHT`]). The verb reports it and
    /// stops; [`service`] re-arms the request and runs it once the door opens.
    InFlight, RecoveryWords, // KEYBOOT (B688): the recovery words are on the glass — no capture may hold them
    /// PRTSCR-ASYNC/UNPLUG — the USB volume this capture was writing left (or was replaced by a
    /// different disk on a recycled xHCI slot) between two slices: `(target, name, bytes reached,
    /// wanted)` — and the target is the one the capture OPENED, which is the whole point of naming
    /// it here: the disk now under the handle may be a different one.
    /// The write that would have gone through the now-stale handle was NOT issued.
    Vanished(VolId, String, usize, usize),
}

impl Refusal {
    /// One honest serial line naming the reason AND what was inspected. Mirrors the WINX-8 skip
    /// lines: a guard with a `return`, never a panic, never silence.
    pub fn report(&self) {
        match self {
            // PRTSCR-HOME: the ONE line a no-session capture costs. It names the reason token, says
            // plainly that nothing was written, and names what would end the refusal — so an
            // operator reading a boot log is never left to wonder where the file went.
            Refusal::NoSession(why) => serial_println!(
                ":: PRTSCR: no user session (reason={}) — a capture belongs to a user's own {} folder (theme={}) and there is none; NOTHING WRITTEN (no name chosen, no volume touched) — capture skipped ::",
                why,
                DIR_CAPTURE.0,
                crate::video::theme::NAME
            ),
            Refusal::NotYours(w) => serial_println!(":: PRTSCR: refused by the volume ({}) — nothing more is written ::", w),
            Refusal::LoggedOut => serial_println!(":: PRTSCR: the session was logged out — capture ended ::"),
            Refusal::NoPanel => serial_println!(
                ":: PRTSCR: no panel attached (or the panel lock was contended while masked) — capture skipped ::"
            ),
            Refusal::NoFormat(f) => serial_println!(
                ":: PRTSCR: panel layout {:?} has no RGB inverse — capture skipped ::", f
            ),
            Refusal::NoVolume(e) => serial_println!(
                ":: PRTSCR: no FAT volume on the program-source or USB handles ({:?}; handles={}) — capture skipped ::",
                e,
                crate::drivers::block::source_census()
            ),
            Refusal::ReadOnly(v, label, why) => serial_println!(
                ":: PRTSCR: REFUSED READ-ONLY (source={} serial=0x{:08X} label={} reason={}) — no writable USB volume attached either — capture skipped ::",
                v.source,
                v.serial,
                if label.is_empty() { "-" } else { label.as_str() },
                why
            ),
            Refusal::AllTaken(v) => serial_println!(
                ":: PRTSCR: SCREEN0.PNG..SCREEN{}.PNG all present in the capture directory — capture skipped (nothing overwritten) :: source={} serial=0x{:08X} ::",
                MAX_CAPTURES - 1,
                v.source,
                v.serial
            ),
            Refusal::Encode(e, w, h, need) => serial_println!(
                ":: PRTSCR: encoder declined ({:?}) for {}x{} needing {} bytes — capture skipped ::",
                e, w, h, need
            ),
            Refusal::Fat(v, what, e) => serial_println!(
                ":: PRTSCR: {} failed {} ({:?}; handles={}) — capture skipped :: source={} serial=0x{:08X} ::",
                what,
                fat_errno(*e),
                e,
                crate::drivers::block::source_census(),
                v.source,
                v.serial
            ),
            Refusal::Short(v, name, written, wanted) => serial_println!(
                ":: PRTSCR: {} short write {} of {} bytes — capture INCOMPLETE :: source={} serial=0x{:08X} ::",
                name, written, wanted, v.source, v.serial
            ),
            Refusal::RecoveryWords => serial_println!(":: PRTSCR: REFUSED (reason=recovery-words) — the recovery key is on the glass and is never written; NOTHING WRITTEN — capture skipped ::"), Refusal::InFlight => serial_println!( // KEYBOOT (B688)
                ":: PRTSCR: refused — capture in flight (another task holds the capture door; a key request is re-armed and runs after it) ::"
            ),
            Refusal::Vanished(v, name, done, total) => serial_println!(
                ":: PRTSCR: {} — volume vanished mid-capture at {}/{} bytes (usb geometry retracted or a newer publish replaced it; handles={}) — capture ABANDONED, nothing written through the stale handle :: source={} serial=0x{:08X} ::",
                name,
                done,
                total,
                crate::drivers::block::source_census(),
                v.source,
                v.serial
            ),
        }
    }

    /// The one-sentence form for a console. The serial line above carries the forensics; the panel
    /// clips at 128-180 columns, so the operator gets the verdict and the capture gets the census
    /// (FATVERB's two-sinks-two-lengths rule).
    pub fn sentence(&self) -> String {
        match self {
            Refusal::NoSession(why) => alloc::format!(
                "screenshot: refused ({}) — a screenshot is saved to a user's own {} and nobody is logged in",
                why, DIR_CAPTURE.0
            ),
            Refusal::NotYours(w) => alloc::format!("The screenshot wasn't saved: {}.", w),
            Refusal::LoggedOut => String::from("screenshot: stopped: the session was logged out"),
            Refusal::NoPanel => String::from("screenshot: no panel attached"),
            Refusal::NoFormat(f) => alloc::format!("screenshot: panel layout {:?} has no RGB inverse", f),
            Refusal::NoVolume(e) => alloc::format!("screenshot: no FAT filesystem ({:?})", e),
            Refusal::ReadOnly(v, _, _) => {
                alloc::format!("screenshot: REFUSED READ-ONLY ({}); plug a writable USB FAT volume", v.source)
            }
            Refusal::AllTaken(v) => alloc::format!(
                "screenshot: SCREEN0..SCREEN{}.PNG all present on {} — delete one", MAX_CAPTURES - 1, v.source
            ),
            Refusal::Encode(e, w, h, need) => {
                alloc::format!("screenshot: encoder declined ({:?}) for {}x{} ({} bytes)", e, w, h, need)
            }
            Refusal::Fat(v, what, e) => {
                alloc::format!("screenshot: {}: {} ({:?}) on {}", what, fat_errno(*e), e, v.source)
            }
            Refusal::Short(_, name, written, wanted) => {
                alloc::format!("screenshot: {}: short write {} of {} bytes", name, written, wanted)
            }
            Refusal::RecoveryWords => String::from("screenshot: refused (recovery-words) — the recovery key is on the screen"), Refusal::InFlight => { // KEYBOOT (B688)
                String::from("screenshot: a capture is already in flight — retry after its verdict")
            }
            Refusal::Vanished(_, name, done, total) => alloc::format!(
                "screenshot: {}: volume vanished mid-capture at {}/{} bytes", name, done, total
            ),
        }
    }
}

/// The errno spelling the shell's FAT verbs use, so a PRTSCR line and an `ls` line name the same
/// failure the same way. (`shell::fat_errno` is private to that file; this is the same mapping over
/// the same public enum.)
fn fat_errno(e: FatError) -> &'static str {
    match e {
        FatError::NoDisk => "-ENODEV",
        FatError::Io => "-EIO",
        FatError::NotFat => "-ENOTSUP",
        FatError::Unsupported => "-EINVAL",
        FatError::NotFound => "-ENOENT",
        FatError::IsDirectory => "-EISDIR",
        FatError::BadChain => "-EIO",
        FatError::NoSpace => "-ENOSPC",
        FatError::OutOfVolume => "-EIO",
        FatError::Busy => "-EAGAIN", FatError::NoMemory => "-ENOMEM", FatError::Stale => "-EIO", // BUSYACCOUNTS (SR10241); FATREPLACE (SR10253): a refused stale publish
        FatError::HalfMoved => "-EIO",
    }
}

/// Run a FAT operation, retrying a `Busy` answer with bounded patience.
///
/// `Busy` means the block device was on loan and this call declined to wait for it — a healthy slow
/// transaction, not a failure. `fs::fat`'s own RMW wrappers retry it exactly this way; the budget is
/// the same hardware-handshake budget, so an operation that never gets the loan still terminates and
/// still tells the truth (`-EAGAIN`) instead of spinning.
///
/// `hlt` only while unmasked: halting with interrupts off is the WEDGE-8 death, and the block layer
/// makes the same distinction at its own claim site.
fn busy_retry<R>(mut op: impl FnMut() -> Result<R, FatError>) -> Result<R, FatError> {
    let start = crate::arch::now_cycles();
    let budget = crate::arch::hw_wait_budget();
    for _ in 0..BUSY_ATTEMPTS {
        match op() {
            Err(FatError::Busy) => {}
            other => return other,
        }
        if crate::arch::now_cycles().wrapping_sub(start) >= budget {
            break;
        }
        if !crate::arch::irqs_masked() {
            crate::hlt();
        }
    }
    Err(FatError::Busy)
}

/// PRTSCR-VOL — mount the volume a capture may write, by the two-rung ladder the module note
/// states: the program source when it admits writes, else the dedicated USB mass-storage handle.
///
/// The refusal returned when BOTH rungs decline describes rung 1 — the more informative failure:
/// `ReadOnly` names the vetoing source (and its report adds that no writable USB volume was
/// attached either), `NoVolume` carries the mount error and the handle census. Rung 2 is consulted
/// fresh on every call, which is what makes a LATER-ARRIVING stick reachable: `usb_info()` re-reads
/// the registry, so the pass after `publish_usb_geometry` runs sees the new volume with no cache to
/// invalidate.
fn mount_capture_target() -> Result<FatFs, Refusal> {
    let (primary, r1) = match crate::fs::fat::mount_program_source() {
        Ok(fs) => match fs.write_veto() {
            None => {
                vol_mounted(1, &fs);
                return Ok(fs);
            }
            Some(why) => (Refusal::ReadOnly(vol_id(&fs), fs.label(), why), VOL_R_READONLY),
        },
        Err(e) => (Refusal::NoVolume(e), VOL_R_NOVOLUME),
    };
    // Rung 2: the stick under its OWN handle — never the ambient global, whose FRGUARD veto is not
    // ours to bypass. Gated on the registry so an absent stick costs one lock, not a mount attempt.
    // `r2` is advanced past each test it survives, so the decline witness names the LAST thing that
    // was true rather than a single undifferentiated "no".
    let mut r2 = VOL_R_ABSENT;
    if crate::drivers::block::usb_info().is_some() {
        r2 = VOL_R_MOUNTFAIL;
        if let Ok(fs) = crate::fs::fat::mount_source(crate::fs::fat::BlockSource::Usb) {
            r2 = VOL_R_VETOED;
            // `Usb`'s write_veto is `None` today; asked anyway so this ladder keeps telling the
            // truth if that arm ever grows a refusal.
            if fs.write_veto().is_none() {
                vol_mounted(2, &fs);
                return Ok(fs);
            }
        }
    }
    vol_declined(r1, r2);
    Err(primary)
}

/// PRTSCR-ASYNC/UNPLUG — does this mount ride the USB stick, and is therefore hot-unpluggable
/// underneath an open sliced capture?
///
/// Two ways it can, and both must be caught, because [`mount_capture_target`]'s two rungs reach the
/// same disk by different names:
///
///  * rung 2 mounted it explicitly — `source_name()` is `BlockSource::Usb`'s;
///  * rung 1 mounted the PROGRAM SOURCE and on x86 that IS the stick, because
///    `publish_usb_geometry` claims the global slot as well as the dedicated one on any target
///    without the aarch64 backend selector. The two handles are the same disk exactly when the
///    ENUMERATOR says so, which is what [`crate::fs::fat::same_device`] asks.
///
/// CLONEALIAS (orin 24, rmbp-ledger B98): this used to compare `slot_id` here, inline. It is now
/// the one predicate `fs::bootdisk::admit` also uses — deliberately, and deliberately TIGHTER than
/// what it replaced: `same_device` adds the `num_blocks` check (a freed slot handed to some other,
/// differently sized device no longer reads as the same disk) and makes the slot-0 refusal an
/// EXPLICIT guard instead of a property of the sentinel. Two same-device tests that can drift apart
/// is the defect class this closes; there is one test, and it has two callers.
///
///  * **Pi** — the microSD holds the global with `slot_id: 0` while a stick holds the USB handle.
///    The `slot_id != 0` clause fails FIRST, so the answer is `false` by the guard rather than
///    incidentally by a slot mismatch, and a capture to the card is NOT probed: pulling an
///    unrelated stick must not refuse it. This is pi 7's caveat on the old comparison — "safe ONLY
///    because slot 0 is never a real xHCI device (`xhci/mod.rs:2890`; the SD sentinel is
///    `emmc2.rs:632`), and if that invariant moves the Pi's card is misclassified USB-backed and
///    `volume_alive()` probes a generation that never advances → permanent refusal" — turned from
///    a comment into code.
///  * **x86** — one card under both handles: same live slot, same `num_blocks`, so `true`,
///    unchanged.
fn usb_backed(fs: &FatFs) -> bool {
    let name = fs.source_name();
    if name == BlockSource::Usb.name() {
        return true;
    }
    if name == BlockSource::Default.name() {
        return match (crate::drivers::block::info(), crate::drivers::block::usb_info()) {
            (Some(global), Some(usb)) => crate::fs::fat::same_device(&global, &usb),
            _ => false,
        };
    }
    false
}

/// The first `SCREEN<n>.PNG` the CAPTURE DIRECTORY does not already hold.
///
/// Asks the filesystem per candidate rather than scanning a directory listing, because
/// `locate_in_dir` matches on BOTH the 8.3 short name and any long name — a file whose long name
/// differs from its short name would slip past a listing scan and then be duplicated by
/// `create_in_dir`, which does not de-duplicate.
///
/// PRTSCR-HOME: `dir` is [`ensure_capture_dir`]'s answer — the user's own capture folder
/// (SCRSHOT-DESKTOP: `Desktop` under CRISPY) — where it used to be a hardcoded `0` (the volume
/// root). The index therefore counts PER USER, which is what an operator expects: two users each
/// get their own `SCREEN0.PNG`, and neither can exhaust the other's hundred names.
///
/// SCRSHOT-DESKTOP (R60) demoted this from THE naming rule to the FALLBACK one — see
/// [`choose_name`], which prefers a clock stamp and lands here when there is no clock to stamp
/// with. Unchanged in every other respect, deliberately: a boot with no wall clock is the ordinary
/// case on both lanes today, so this is not a legacy corner but the path most captures take.
fn next_free_name(fs: &FatFs, dir: u32) -> Result<String, Refusal> {
    for n in 0..MAX_CAPTURES {
        let name = alloc::format!("SCREEN{}.PNG", n);
        match busy_retry(|| match fs.locate_in_dir(dir, &name) {
            Ok(hit) => Ok(Some(hit)),
            Err(FatError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }) {
            Ok(None) => return Ok(name),
            Ok(Some(_)) => continue,
            Err(e) => return Err(Refusal::Fat(vol_id(fs), "capture directory lookup", e)),
        }
    }
    Err(Refusal::AllTaken(vol_id(fs)))
}

// ─────────── FATLFN (R60) — THE NAME, AND WHAT IT COST TO BE ABLE TO SAY IT ───────────────
//
// **WHAT A MAC WRITES:** `Screenshot 2026-09-22 at 17.31.02.png`. Thirty-six characters, a space,
// two of them, and three dots. **AND WHAT THIS FILESYSTEM WRITES, SINCE 2026-09-22:** the same
// thing. For the fourteen hours between SCRSHOT-DESKTOP and FATLFN this block said the opposite,
// and it was true then: `format_83` (`fs/fat.rs`) enforces base `1..=8`, extension `0..=3`, one
// dot, legal short-name bytes, and the Mac name is not merely long — every one of its separators
// is illegal in an 8.3 field. That was a MISSING FEATURE, named here rather than packed around.
//
// **THE FEATURE WAS LFN WRITE, AND THE READ HALF WAS ALREADY BUILT.** `fs/fat.rs`'s `LfnBuf`
// decodes the 0x0F-attribute VFAT component slots that precede a short entry and checksum-validates
// the run against that short name (PI-FS-3); `DirEntry::eq_name` then matches either spelling.
// FATLFN added the inverse of exactly that, and only that: EMIT the component slots (13 UTF-16
// units each, reverse order, `LAST_LONG_ENTRY` on the first written), the SAME one-byte checksum
// over the 11-byte short field, a CONTIGUOUS run of slots plus the short entry from an allocator
// that grows the directory, and a non-colliding `NAME~1` alias — `SCREEN~1.PNG` for the name above.
// Nothing in THIS file had to change but [`clock_name`]: the capture writes through
// `create_in_dir`, and that is the function FATLFN taught to route. See `fs/fat.rs` §FATLFN and
// `docs/dev/OS/09_FILESYSTEM/vfs.md` §16; `screenshot.md` §13 was the specification and is closed.
//
// **DOTS WHERE A MAC WRITES COLONS, AND THAT IS THE MAC'S OWN ANSWER TOO.** `HH.MM.SS`, not
// `HH:MM:SS`: a colon is illegal in a VFAT LONG name as well (`fat::lfn_units` refuses it), and
// macOS writes the dotted form on a FAT volume for the same reason. Two properties survive from
// the `MMDDHHMM.PNG` that stood here, and the third is repaired rather than defended:
//
//  * **It sorts chronologically.** Most-significant field first, fixed width, so a directory listed
//    in name order is listed in time order — the single property a screenshot folder is actually
//    used through, and the one `SCREEN<n>` also has but only by accident of creation order.
//  * **It is READ, not decoded.** `2026-09-22 at 17.31.02` is a date in the order a human says one;
//    nobody needs this comment to read it. A packing like `S0922173` (base-36 minutes, a leading
//    letter to dodge a rule) buys a field and costs every future reader, which is the trade this
//    tree refuses on principle — and with 255 characters available there is no field left to buy.
//  * **Nothing is dropped any more.** The YEAR and the SECONDS that could not fit in eight
//    characters are both in the name, so the collision window shrank from a MINUTE to a SECOND.
//    Two captures inside one second still collide, and that is still handled by FALLING BACK to the
//    `SCREEN<n>` ladder with the reason on the wire ([`choose_name`]), never by overwriting, and
//    never by lying about the moment.
//
// **AND TODAY IT IS STILL THE FALLBACK THAT RUNS, ON BOTH LANES — MEASURED, NOT ASSUMED.**
// `clock::now()` answers `None` until something seeds the anchor this boot, and nothing does:
// QEMU's hermetic slirp gateway answers no NTP (`:: SMOLNET: [sntp] 10.0.2.2 no reply — clock
// unsynced ::`) and the rMBP's flight-11 capture reads `clock=unsynced` on its own menu-bar
// witness at 43 s. There is no RTC read on either arch's boot path. So every capture today is named
// by the ladder and says `name_from=clock-unset` for it; the clock arm is proved instead by
// `fat::fatlfn_run`, which drives [`mac_name`] on a FIXED synthetic moment and scores the string,
// and it lights up for real the day `date -s`, SNTP on a real network, or an RTC seeds the anchor.

/// FATLFN (R60) — the MAC'S OWN SPELLING for the current wall-clock moment, or `None` when the
/// clock has never been set this boot. Was `MMDDHHMM.PNG` (SCRSHOT-DESKTOP) for exactly as long as
/// the create path could write nothing else; `fs/fat.rs` §FATLFN writes VFAT long names now, so the
/// truncation that dropped the year and the seconds is retired and the name is the whole moment.
/// `None` is not an error and is not rare: see the block above — it is what BOTH lanes read today.
/// The caller turns it into the `SCREEN<n>` ladder and a reason token, so the wire always says
/// which naming rule produced the file rather than leaving it to be inferred from the shape.
fn clock_name() -> Option<String> {
    let t = crate::clock::now()?;
    // `WallTime::is_valid` is the same predicate `clock.rs` gates its own consumers on; a moment it
    // rejects (the year-2107 saturation tail) must not become a file name whose digits are a lie.
    if !t.is_valid() {
        return None;
    }
    Some(mac_name(&t))
}
/// FATLFN — `Screenshot YYYY-MM-DD at HH.MM.SS.png`, as a PURE function of the moment, so the fixture can score the FORMATTER on a synthetic time on a lane that has no clock. The seconds are dotted, not colonned: a colon is illegal in a VFAT long name (`fat::lfn_units` refuses it) and a Mac writes it this way for the same reason on a FAT volume. 36 chars, two spaces, three dots — three component slots plus the short entry.
pub fn mac_name(t: &crate::clock::WallTime) -> String { alloc::format!("Screenshot {:04}-{:02}-{:02} at {:02}.{:02}.{:02}.png", t.year, t.month, t.day, t.hour, t.min, t.sec) }

/// SCRSHOT-DESKTOP (R60) — **the capture's file name, and the token that says which rule made it.**
///
/// Preference order, and each step's fallback is a REPORTED fact rather than a silent one:
///
///  1. `MMDDHHMM.PNG` from [`clock_name`], when the clock is set AND that name is free -> `clock`.
///  2. The clock is set but the name is taken (two captures inside one minute, which the Orin's
///     ~8 s capture can reach and the rMBP's ~70 s one cannot) -> the ladder, `clock-taken`.
///  3. No clock this boot, the ordinary state of every board today -> the ladder, `clock-unset`.
///
/// **Never overwrites**, in any branch: step 1 asks the filesystem for the candidate and takes it
/// only on `NotFound`, exactly as [`next_free_name`] does per index, and for the same reason
/// (`locate_in_dir` matches long names too, so a listing scan would miss an alias and
/// `create_in_dir` does not de-duplicate).
fn choose_name(fs: &FatFs, dir: u32) -> Result<(String, &'static str), Refusal> {
    if let Some(name) = clock_name() {
        match busy_retry(|| match fs.locate_in_dir(dir, &name) {
            Ok(hit) => Ok(Some(hit)),
            Err(FatError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }) {
            Ok(None) => return Ok((name, "clock")),
            Ok(Some(_)) => return Ok((next_free_name(fs, dir)?, "clock-taken")),
            Err(e) => return Err(Refusal::Fat(vol_id(fs), "capture directory lookup", e)),
        }
    }
    Ok((next_free_name(fs, dir)?, "clock-unset"))
}

/// PRTSCR — **capture the panel and write it to the volume root as a PNG.** Task context only.
///
/// PRTSCR2: the door. One capture at a time on the whole machine — the body is [`capture_inner`],
/// and [`IN_FLIGHT`] is released HERE, after it returns, whichever of its exits it took. A second
/// caller is told [`Refusal::InFlight`] and is never let past `next_free_name`, which is the only
/// point at which two captures could choose one name.
pub fn capture() -> Result<Shot, Refusal> {
    if IN_FLIGHT
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return Err(Refusal::InFlight);
    }
    let verdict = capture_inner();
    END.free();
    IN_FLIGHT.store(false, Ordering::Release);
    verdict
}

/// The capture proper, under the door [`capture`] holds — the SAME state machine [`service`]
/// slices, driven straight to completion here.
///
/// PRTSCR-ASYNC: the synchronous form is kept, and kept as a driver of the sliced machine rather
/// than a second copy of the work, because two callers genuinely want a verdict in hand — the
/// `screenshot` shell verb (which prints a sentence to the console it was typed at) and
/// [`selftest_once`] (which reads the file back and scores it). What they lose is nothing: the wire
/// is identical, and the slice boundaries they run through are the same ones the key path parks at.
fn capture_inner() -> Result<Shot, Refusal> {
    let mut job = begin_as(Actor::for_line(), person())?; // the `screenshot` and `shot` lines: whoever typed them
    loop {
        if let Some(shot) = job.slice()? {
            return Ok(shot);
        }
    }
}

/// PRTSCR-ASYNC — one slice's worth of budget, in `arch::now_cycles()` units. See
/// [`SLICE_BUDGET_DIV`] for why the arch's hardware-wait budget is the right thing to divide.
fn slice_budget() -> u64 {
    let b = crate::arch::hw_wait_budget() / SLICE_BUDGET_DIV;
    // A calibration that has not happened yet must not produce a zero-length slice that makes no
    // progress per pass: one unit of work always runs, so the floor only bounds the LOOP.
    if b == 0 { 1 } else { b }
}

/// PRTSCR-ASYNC — a capture in progress: everything the next slice needs and nothing it does not.
///
/// `FatFs` is a handful of scalars and `FrameBuffer` is a `Copy` handle whose base is a `usize`
/// precisely so it can live in a static (`framebuffer.rs`'s `unsafe impl Send`), so parking this
/// between passes introduces no new sharing claim: the panel is read exactly as the one-shot capture
/// read it — without the panel lock, through the handle, tearing accepted (see the module note).
struct Job {
    /// Whose capture this is (QUARRYPRINCIPAL C6, SR10298): every byte of a routed capture is written, and an unfinished
    /// file unlinked, as this principal. Moved with the job between passes, never shared.
    who: Actor,
    /// Whose press it was (`postbox::person` then): its post is theirs alone.
    asked: u32,
    fs: Option<FatFs>, vol: VolId, owner: Option<String>, // SCREENSHOTFAT (B556): `fs` is `None` when the capture writes the native home (rung 0, no FAT mounted); `vol` is the target's identity either way; `owner` the HOMEPRIV row stamped on the file
    panel: FrameBuffer,
    /// `SCREEN<n>.PNG`. Moved out into the [`Shot`] at the verdict.
    name: String,
    /// PRTSCR-HOME — the resolved capture directory's first cluster (the user's
    /// `Pictures/Screenshots`), and its on-disk spelling for the witness. Settled in [`Job::begin`],
    /// before a pixel is read, so a sliced capture cannot change its mind about where it is going.
    dir_cluster: u32,
    dir: String,
    width: u32,
    height: u32,
    /// SHOTREGION — what is captured: kind (0 panel, 1 region, 2 window) and the rectangle's panel origin; `width`/`height` are its size.
    kind: u32,
    rx: u32,
    ry: u32,
    /// The reserved length the `-> capturing` line published. Denominator of the slice witness.
    need: usize,
    /// Slices spent so far — the witness's `n`, and what [`SLICE_LINES_MAX`] caps.
    slices: u32,
    /// PRTSCR-ASYNC/UNPLUG — this mount rides the hot-unpluggable USB stick ([`usb_backed`]), so
    /// the liveness probe applies to it. `false` for the Pi's microSD and QEMU's `test-fat` image,
    /// where the probe would cost a lock per unit and can never fire.
    usb_backed: bool,
    /// PRTSCR-ASYNC/UNPLUG — `block::usb_publish_gen()` as it stood when this job opened. A DIFFERENT
    /// value means an arrival has republished the handle since — a replug, or another disk on a
    /// recycled xHCI slot — and this job's parked `FatFs` addresses a volume that is no longer there.
    vol_gen: u64,
    /// SHOTMOUNT (SO19): the capture's destination as the MOUNT TABLE spells it (`/home/una/Desktop/<name>`),
    /// and whether the bytes go through it once the entry is created there. `false` = the FAT-direct
    /// fallback took the write (the mount table could not create the entry), which the witness names
    /// `via=fat` and the spec forbids.
    vpath: String,
    /// The entry was made through the mount table (else by the FAT-direct fallback).
    routed: bool,
    phase: Phase,
}

/// SHOTZIP — the capture is ONE streaming phase now: pixels go into the compressing encoder, and
/// every finished PNG piece (the header, then IDAT chunks of at most 64 KiB, then IEND) is written to
/// the volume IN ORDER as soon as it exists, so nothing the size of the image is ever held. The
/// on-medium bytes stay a valid PREFIX of the final file at every slice boundary.
enum Phase {
    Stream(Stream),
    /// Transient placeholder while a unit of work owns the phase by value. Never observed by a
    /// caller: every path that takes the phase out puts one back or returns a verdict.
    Spent,
}

/// SHOTZIP — everything the streaming phase carries between units.
struct Stream {
    enc: PngEncoder,
    /// One scanline of RGB, reused.
    row: Vec<u8>,
    /// Rows pushed into the encoder.
    y: u32,
    /// The PNG piece being written, and how much of it the volume has taken.
    buf: Vec<u8>,
    buf_at: usize,
    /// The directory entry exists (it is created when the first piece is ready).
    created: bool,
    /// Bytes on the medium — the file offset of the next write, and the witness's `bytes_written`.
    done: usize,
    first: u32,
    size: u32,
    dir_lba: u64,
    dir_off: usize,
    /// `arch::ms()` milliseconds spent inside the encoder (rows + finish), for `enc_ms=`.
    enc_ms: u64,
}

/// What one unit of work produced.
enum Step {
    More(Phase),
    Done(Shot),
}

impl Job {
    /// Everything that can refuse, and nothing that takes time — the order [`capture_inner`] used
    /// to run inline. The panel and the volume are settled, the name is chosen and announced, and
    /// the output buffer is reserved, all before a single pixel is read.
    fn begin(who: Actor, asked: u32) -> Result<Job, Refusal> {
        // 0. PRTSCR-HOME — **WHOSE capture is this?** First of all the refusals, ahead of the panel
        //    and ahead of the volume, because a capture that can belong to nobody must not spin up
        //    the PRTSCR-VOL ladder, must not choose a name, and must not create a directory entry.
        //    Putting the check here is what makes "zero bytes written" a structural property rather
        //    than a claim: on a no-session boot this returns before any of the three can happen.
        #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] if crate::video::crystal::login::words_up() { return Err(Refusal::RecoveryWords); } let plan = live_plan()?; // KEYBOOT (B688): FIRST of all, while the recovery words are on the glass nothing is captured (LINE-NEUTRAL append, before this comment)

        // 1. The panel — through the sanctioned door, and only for the HANDLE. See the module note.
        let panel = crate::video::panel_snapshot().ok_or(Refusal::NoPanel)?;
        if !panel.is_ready() {
            return Err(Refusal::NoPanel);
        }
        let info = panel.info();
        if !matches!(info.pixel_format, PixelFormat::Rgb | PixelFormat::Bgr) {
            return Err(Refusal::NoFormat(info.pixel_format));
        }
        let named = named(); let (kind, rx, ry, width, height) = if named.is_some() { (0, 0, 0, info.width as u32, info.height as u32) } else { take_rect(info.width as u32, info.height as u32) }; // GLASSEYES (B343): a named state shot is always the whole panel and leaves an armed rectangle armed. SHOTREGION: the whole panel unless a rectangle is armed

        // 2. The volume. SCREENSHOTFAT (B556): rung 0 is the session's own home on the native root, asked FIRST; only
        //    when the root is not native does the PRTSCR-VOL ladder (module note) run — `mount_capture_target`, NOT
        //    `mount_program_source`: rung 2 is the whole reason a read-only-boot-medium FAT-only bench can capture at all.
        let native = native_capture_dir(&who, &plan); let fs = if native.is_some() { None } else { Some(mount_capture_target()?) }; // SCREENSHOTFAT (B556): flight 33 — the ladder ran first, rung 1 met the R99-sacred boot FAT and refused before the native home was ever asked
        // PRTSCR-ASYNC/UNPLUG: the two facts the liveness probe compares against, taken now, while
        // the volume is known good. `usb_publish_gen` is read AFTER the mount so a publish that
        // raced the mount is already reflected — a stale-low generation would refuse a live disk.
        let usb_backed = fs.as_ref().map(usb_backed).unwrap_or(false); // SCREENSHOTFAT: the native home is not the hot-unpluggable stick
        let vol_gen = crate::drivers::block::usb_publish_gen();

        // 3. PRTSCR-HOME — the user's own folder, created if absent, on THIS volume. One witness
        //    line per capture (`ensure_capture_dir` prints it), never one per slice.
        let vol = fs.as_ref().map(vol_id).unwrap_or(NATIVE_VOL); let owner = if native.is_some() { home_owner(&plan) } else { None }; // SCREENSHOTFAT (B556): the target's identity (`source=unafs` for rung 0) and the home's HOMEPRIV owner row the file is stamped with. VOLUMES (B366) M1: on a native root the folder is made through the mount table, never on the FAT
        let (dir_cluster, dir) = match native { Some(r) => (NATIVE_DIR, r?), None => ensure_capture_dir(fat(&fs)?, &plan)? };

        // 4. A name nothing else owns, IN THAT DIRECTORY.
        // SCRSHOT-DESKTOP (R60): `choose_name`, not `next_free_name` — the clock stamp when there is
        // a clock, the ladder when there is not, and a token saying which. Same never-overwrite
        // contract in both arms; see the naming block above `clock_name`.
        let (name, name_from) = if dir_cluster == NATIVE_DIR { native_pick(&who, vol, &dir, &named, kind)? } else if let Some((_, n)) = &named { (named_replace(&who, fat(&fs)?, dir_cluster, &plan, n)?, "named") } else if kind != 0 { (shot_name(fat(&fs)?, dir_cluster)?, if shot_clock_name().is_some() { "clock" } else { "clock-unset" }) } else { choose_name(fat(&fs)?, dir_cluster)? };

        // PRTSCR2: name it on the wire BEFORE it can exist on the medium. From here every exit is
        // one of `-> OK`, a `— capture skipped` refusal, or a boot that ended inside this capture.
        // PRTSCR-ASYNC moved what that last one leaves behind: no longer always a 0-byte entry but
        // an entry SHORTER than the reserved length, because the size is published per slice.
        let need = PngEncoder::encoded_len(width, height).unwrap_or(0);
        serial_println!(
            ":: PRTSCR: {} {}x{} name_from={} -> capturing (streamed in IDAT chunks of <= {} bytes, 0 bytes reserved; stored-size bound {}; the verdict line follows — a boot cut before it leaves a truncated PNG with no IEND) ::",
            name, width, height, name_from, crate::video::png::CHUNK, need
        );

        // 5. The encoder. `PngEncoder::new` reserves the whole output up front, so an allocator
        //    refusal arrives here — before any pixel is read — rather than halfway down the screen.
        let enc =
            PngEncoder::new(width, height).map_err(|e| Refusal::Encode(e, width, height, need))?;
        let mut row: Vec<u8> = Vec::new();
        if row.try_reserve_exact(width as usize * 3).is_err() {
            return Err(Refusal::Encode(PngError::OutOfMemory, width, height, need));
        }

        let vpath = alloc::format!("{}/{}/{}", plan.home_str(), cur_leaf().0, name);
        Ok(Job {
            who, asked, fs, vol, owner,
            panel,
            name,
            dir_cluster,
            dir,
            width,
            height,
            kind,
            rx,
            ry,
            need,
            slices: 0,
            usb_backed,
            vol_gen,
            vpath,
            routed: false,
            phase: Phase::Stream(Stream {
                enc,
                row,
                y: 0,
                buf: Vec::new(),
                buf_at: 0,
                created: false,
                done: 0,
                first: 0,
                size: 0,
                dir_lba: 0,
                dir_off: 0,
                enc_ms: 0,
            }),
        })
    }

    /// PRTSCR-ASYNC/UNPLUG — is the volume this job opened still the volume it would be writing?
    ///
    /// Both of rung 2's facts, because they answer different halves of the question: the geometry
    /// publish still standing (`usb_info().is_some()` — the stick did not simply leave) AND the
    /// publish generation unchanged (no arrival has replaced it with a different disk on the same
    /// or a recycled slot). See the module note's UNPLUG section for why presence alone is not
    /// enough: the block layer's own bounds check would pass a stale LBA against a NEW disk.
    ///
    /// Cheap: two atomic loads and, for the first, one uncontended spin lock — per volume-touching
    /// step, of which a capture has a few hundred, against the ~1900 sector reads the same capture
    /// already spends on chain walks.
    fn volume_alive(&self) -> bool {
        if !self.usb_backed {
            return true;
        }
        crate::drivers::block::usb_info().is_some()
            && crate::drivers::block::usb_publish_gen() == self.vol_gen
    }

    /// PRTSCR-ASYNC — run units of work until the slice budget is spent, then hand the machine
    /// back. `Ok(None)` means "more to do"; `Ok(Some(shot))` is the finished capture.
    ///
    /// The budget is checked AFTER a unit, never before: one unit always runs, so a caller whose
    /// clock is not yet calibrated still makes progress and cannot livelock.
    fn slice(&mut self) -> Result<Option<Shot>, Refusal> {
        if END.stops(&self.who) {
            let end = self.abandon();
            serial_println!("[prtscr] capture {} ended: its session closed, unfinished file {:?}", self.name, end);
            return Err(Refusal::LoggedOut);
        }
        let start = crate::arch::now_cycles();
        let budget = slice_budget();
        loop {
            let phase = core::mem::replace(&mut self.phase, Phase::Spent);
            match self.unit(phase)? {
                Step::Done(shot) => return Ok(Some(shot)),
                Step::More(next) => self.phase = next,
            }
            if crate::arch::now_cycles().wrapping_sub(start) >= budget {
                self.slices += 1;
                if self.slices <= SLICE_LINES_MAX {
                    let done = match &self.phase {
                        Phase::Stream(st) => st.done,
                        _ => 0,
                    };
                    serial_println!(
                        ":: PRTSCR: slice n={} bytes={}/{} ::",
                        self.slices,
                        done,
                        self.need
                    );
                }
                return Ok(None);
            }
        }
    }

    /// QUARRYPRINCIPAL C6 (SR10298): give the capture up and unlink what it has written, by the road that made it: a routed
    /// file through the mount table as the job's own principal (native and FAT roots alike), a FAT-direct one by the entry
    /// this job made, and only when it knows where that entry is. Nothing made yet: nothing is touched.
    fn abandon(&mut self) -> Ended {
        let phase = core::mem::replace(&mut self.phase, Phase::Spent);
        let made = matches!(&phase, Phase::Stream(st) if st.created);
        let me = &*self;
        let mut unlink = || match &phase {
            Phase::Stream(_) if me.routed => me.who.unlink(&me.vpath).is_ok(),
            Phase::Stream(st) if st.dir_lba != 0 && me.volume_alive() => busy_retry(|| fat_op(&me.fs)?.delete_located(st.dir_lba, st.dir_off, st.first)).is_ok(),
            _ => false,
        };
        END.give_up(&me.who, if made { Some(&mut unlink) } else { None })
    }

    /// One unit of work: [`SLICE_ROWS`] scanlines, or [`SLICE_WRITE`] bytes.
    fn unit(&mut self, phase: Phase) -> Result<Step, Refusal> {
        match phase {
            Phase::Stream(mut st) => {
                // (1) A piece is waiting on the volume: hand it a slice, in order from `done`.
                if st.buf_at < st.buf.len() {
                    // PRTSCR-ASYNC/UNPLUG: probe BEFORE the write, never after.
                    if !self.volume_alive() {
                        return Err(Refusal::Vanished(
                            self.vol,
                            core::mem::take(&mut self.name),
                            st.done,
                            self.need,
                        ));
                    }
                    let take = core::cmp::min(SLICE_WRITE, st.buf.len() - st.buf_at);
                    let at = st.done;
                    let (first, size, dir_lba, dir_off) = (st.first, st.size, st.dir_lba, st.dir_off);
                    let chunk = &st.buf[st.buf_at..st.buf_at + take];
                    let (wrote, new_size, new_first) = if self.routed {
                        // SHOTMOUNT: the slice through the table (`mt.write` at the running offset).
                        match self.who.write(&self.vpath, at as u64, chunk) {
                            Ok(n) => (n, (at + n) as u32, first),
                            Err(crate::fs::vfs::VfsError::Denied) => return Err(Refusal::NotYours(self.who.why(&self.vpath, &crate::fs::vfs::VfsError::Denied))),
                            Err(_) => return Err(Refusal::Fat(self.vol, "write", FatError::Io)),
                        }
                    } else {
                        match busy_retry(|| fat_op(&self.fs)?.write_grow(first, size, dir_lba, dir_off, at as u32, chunk)) {
                            Ok(t) => t,
                            Err(e) => return Err(Refusal::Fat(self.vol, "write", e)),
                        }
                    };
                    if wrote != take {
                        return Err(Refusal::Short(
                            self.vol,
                            core::mem::take(&mut self.name),
                            at + wrote,
                            at + st.buf.len() - st.buf_at,
                        ));
                    }
                    st.done += wrote;
                    st.buf_at += wrote;
                    st.size = new_size;
                    st.first = new_first;
                    return Ok(Step::More(Phase::Stream(st)));
                }
                // (2) Cut the next finished piece out of the encoder. The very first piece (the
                //     signature + IHDR) is ready before any pixel is read, so the directory entry is
                //     created here, once, and every later piece appends to it.
                if st.enc.next_piece(&mut st.buf) {
                    st.buf_at = 0;
                    if !st.created {
                        if !self.volume_alive() {
                            return Err(Refusal::Vanished(
                                self.vol,
                                core::mem::take(&mut self.name),
                                0,
                                self.need,
                            ));
                        }
                        // The same four-step recipe `shell::fs_write` uses, minus the truncate
                        // branch (the name is one the directory does not hold).
                        // SHOTMOUNT (SO19): created THROUGH THE MOUNT TABLE; the FAT-direct create is
                        // the fallback and the witness says `via=fat` — never silently.
                        let made = self.who.create(&self.vpath, crate::fs::vfs::NodeKind::File);
                        let vfs_ok = made.is_ok();
                        if vfs_ok { if stamp_owner(&self.who, &self.vpath, &self.owner) == "failed" { serial_println!("[prtscr] owner stamp path={} -> FAILED (the file stays ownerless)", self.vpath); } // SCREENSHOTFAT (B556): HOMEPRIV — the file is its user's, like the home it lands in
                            self.routed = true;
                        } else if self.dir_cluster == NATIVE_DIR {
                            // VOLUMES (B366) M1: the folder is on the native root; there is no FAT twin to fall back to.
                            if let Err(e @ crate::fs::vfs::VfsError::Denied) = &made {
                                return Err(Refusal::NotYours(self.who.why(&self.vpath, e)));
                            }
                            return Err(Refusal::Fat(self.vol, "create (native home)", FatError::Io));
                        } else {
                            let dc = self.dir_cluster;
                            match busy_retry(|| fat_op(&self.fs)?.create_in_dir(dc, &self.name, 0x20)) {
                                Ok((_, lba, off)) => {
                                    st.dir_lba = lba;
                                    st.dir_off = off;
                                }
                                Err(e) => return Err(Refusal::Fat(self.vol, "create", e)),
                            }
                        }
                        st.created = true;
                    }
                    return Ok(Step::More(Phase::Stream(st)));
                }
                // (3) Nothing to cut: feed the encoder rows until a chunk is ready or the unit's rows
                //     are spent.
                if st.y < self.height {
                    let t0 = crate::arch::ms();
                    let end = core::cmp::min(st.y.saturating_add(SLICE_ROWS), self.height);
                    while st.y < end {
                        let y = st.y;
                        st.row.clear();
                        for x in 0..self.width as usize {
                            // `read_pixel` is the format authority (see the module note); `None`
                            // (a firmware height overrunning its own buffer) is black.
                            let rgb = self.panel.read_pixel(self.rx as usize + x, (self.ry + y) as usize).unwrap_or(0);
                            st.row.push(((rgb >> 16) & 0xFF) as u8);
                            st.row.push(((rgb >> 8) & 0xFF) as u8);
                            st.row.push((rgb & 0xFF) as u8);
                        }
                        st.enc
                            .push_row(&st.row)
                            .map_err(|e| Refusal::Encode(e, self.width, self.height, self.need))?;
                        st.y += 1;
                        if st.enc.ready() {
                            break;
                        }
                    }
                    st.enc_ms += crate::arch::ms().saturating_sub(t0);
                    return Ok(Step::More(Phase::Stream(st)));
                }
                // (4) All rows in: close the zlib stream (its tail drains through (2)).
                if !st.enc.finished() {
                    let t0 = crate::arch::ms();
                    st.enc
                        .finish()
                        .map_err(|e| Refusal::Encode(e, self.width, self.height, self.need))?;
                    st.enc_ms += crate::arch::ms().saturating_sub(t0);
                    return Ok(Step::More(Phase::Stream(st)));
                }
                // (5) IEND is on the medium. The verdict.
                let raw = st.enc.raw_len();
                let deflated = st.enc.deflated_len();
                let ratio10 = if deflated > 0 { raw * 10 / deflated } else { 0 };
                let pass = st.enc.verified() && deflated < raw;
                serial_println!(
                    ":: SHOTZIP: raw={} deflated={} ratio={}.{}x enc_ms={} filter=sub chain={} blocks=fixed-huffman verify=inflate -> {} ::",
                    raw,
                    deflated,
                    ratio10 / 10,
                    ratio10 % 10,
                    st.enc_ms,
                    crate::video::png::MAX_CHAIN,
                    if pass { "PASS" } else { "FAIL" }
                );
                // SHOTMOUNT (SO19): the route witness, once per capture, at the verdict.
                let via_vfs = self.routed;
                // FILETYPE (B307): the writer knows what it wrote — stamp `una:type` (a FAT target
                // prints `[filetype] stamp=skip reason=enotsup`, never silent).
                if via_vfs {
                    let _ = self.who.stamp_type(&self.vpath, crate::fs::filetype::IMAGE_PNG);
                }
                serial_println!(
                    ":: SHOTMOUNT: via={} path={} bytes={} -> {} ::",
                    if via_vfs { "vfs" } else { "fat" },
                    self.vpath,
                    st.done,
                    if via_vfs { "PASS" } else { "FAIL" }
                );
                Ok(Step::Done(Shot {
                    who: self.asked,
                    name: core::mem::take(&mut self.name),
                    width: self.width,
                    height: self.height,
                    bytes: st.done,
                    vol: self.vol,
                    dir: core::mem::take(&mut self.dir),
                    dir_cluster: self.dir_cluster,
                    chunks: st.enc.chunks(),
                    kind: self.kind,
                    rx: self.rx,
                    ry: self.ry,
                    path: core::mem::take(&mut self.vpath),
                }))
            }
            // Unreachable: `slice` is the only caller and it always hands back a live phase.
            // Answered rather than panicked, per this module's guard-with-a-return discipline.
            Phase::Spent => Err(Refusal::Fat(self.vol, "slice", FatError::Io)),
        }
    }
}

// ================================ PRTSCR-ST — THE BOOT-TIME WITNESS ================================
//
// A capture is not provable from a `check` and not provable from a plain `./arroyo test`, because
// the verb needs an operator at a prompt and the key needs a finger. This drives the REAL
// [`capture`] — the same function the verb and the Print Screen edge call, never a transcription of
// it — once, at boot, and then reads back what landed ON THE MEDIUM through the block layer.
//
// **Its own knob, default OFF** (`UNAOS_PRTSCRST=1`), by the rule that gave `hcronst` a knob apart
// from `holocron` and `sdw` one apart from `sdhcblk`: *a boot that did not ask to WRITE the boot
// medium must be incapable of doing so.* Off the knob this function and its call sites vanish
// entirely, so the gate run (`UNAOS_WC=1 ./arroyo test`) and every shipped image are byte-alike.
//
// It does NOT clean up after itself, and that is deliberate — `btbond::selftest_once` sets the same
// precedent. The written file is the deliverable: `./arroyo test-fat sf` leaves a real `SCREEN0.PNG`
// in `builder/fat-sf.img`, which a host can extract with `mcopy` and decode with a real zlib. A
// kernel that says PASS is evidence; a PNG a foreign decoder opens is proof.
//
// Re-running it on an image that already holds captures is safe and is itself a demonstration: the
// free-name search takes the next index, and a hundredth run refuses rather than overwriting.

/// PRTSCR-ST — drive one real capture at boot and verify what reached the medium.
///
/// One-shot, and **the latch is taken only on a pass that reached a WRITABLE volume.** Both of the
/// states that precede one are transient and neither is a verdict:
///
///  * *No volume at all* — storage enumerates asynchronously, so the early passes have none.
///  * *A volume that vetoes writes* — on a machine whose boot medium is read-only by policy (the
///    rMBP's internal SD reader under SDHC-4c) this state is PERMANENT for the program source:
///    flight-3 proved the `BM_SUBSTITUTED` verdict pins `program_source()` to the Sdhc handle and
///    FRGUARD vetoes the global, so no amount of waiting on THAT mount ever ends. The wait is real
///    anyway because [`mount_capture_target`]'s second rung re-reads the USB registry every pass —
///    a FAT stick hot-plugged minutes after boot reaches `publish_usb_geometry`, the next
///    storage-ready pass mounts it under its own handle, and the deferred selftest runs THEN.
///
/// So both states are announced ONCE, for the log's sake, and then waited through — and the moment
/// a writable volume ends a wait, the arrival is announced too, so the log shows the deferred run
/// firing rather than a PASS appearing out of nowhere. A boot that never gets a writable volume
/// (a plain `./arroyo test`, which attaches no FAT-bearing device) leaves exactly one honest line
/// and never a false FAIL.
#[cfg(feature = "prtscrst")]
pub fn selftest_once() {
    use self::ST_DONE as DONE; if crate::tests::defer("prtscr", selftest_once) { return; } // QUIETBOOT (R80): a boot witness — `tests prtscr` fires it.
    static SAID_NO_VOLUME: AtomicBool = AtomicBool::new(false);
    static SAID_READ_ONLY: AtomicBool = AtomicBool::new(false);
    static SAID_NO_SESSION: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Relaxed) {
        return;
    }
    // PRTSCR-HOME: a capture belongs to a user, so this selftest cannot run before one exists. That
    // is a WAIT of exactly the shape the two below already are — announced once, never latched, and
    // it ends the moment a session opens (SO43's login screen at boot, or the `login` verb). It is
    // deliberately NOT a FAIL: on every board today there is no session at boot, and a permanent red
    // that means "the feature is correct and nothing has exercised it" is a broken instrument.
    //
    // It is also FIRST, ahead of the mount, so a no-session boot leaves one line and never churns
    // the PRTSCR-VOL ladder's decline witness on every storage-ready pass.
    if let Err(why) = live_plan() {
        if !SAID_NO_SESSION.swap(true, Ordering::Relaxed) {
            why.report();
            serial_println!(
                ":: PRTSCR-ST: SKIPPED — no user session yet, so there is no {} to capture into (theme={}); still waiting, and this selftest runs on the first pass after a login ::{}",
                DIR_CAPTURE.0,
                crate::video::theme::NAME, st_on()
            );
        }
        return;
    }
    let fs = if native_root() { None } else { Some(match mount_capture_target() { // SCREENSHOTFAT (B556): rung 0 — a native root needs no FAT; the shot reads back through the mount table
        Ok(fs) => fs,
        Err(Refusal::NoVolume(e)) => {
            if !SAID_NO_VOLUME.swap(true, Ordering::Relaxed) {
                serial_println!(
                    ":: PRTSCR-ST: no FAT volume on the program-source or USB handles ({:?}; handles={}) — still waiting; a boot that never gets one leaves the capture selftest SKIPPED ::{}",
                    e,
                    crate::drivers::block::source_census(), st_on()
                );
            }
            return;
        }
        Err(Refusal::ReadOnly(v, _, why)) => {
            if !SAID_READ_ONLY.swap(true, Ordering::Relaxed) {
                serial_println!(
                    ":: PRTSCR-ST: program source is {} (serial=0x{:08X}) and vetoes writes ({}) — still waiting for a writable volume; a FAT USB volume plugged in NOW will be adopted on arrival ::{}",
                    v.source,
                    v.serial,
                    why, st_on()
                );
            }
            return;
        }
        // `mount_capture_target` returns only the two refusals above; anything else would be a
        // future variant, and waiting on it silently would be the dead-loop shape this selftest
        // exists to disprove — so it reports (once, like its siblings) and keeps polling.
        Err(other) => {
            static SAID_OTHER: AtomicBool = AtomicBool::new(false);
            if !SAID_OTHER.swap(true, Ordering::Relaxed) {
                other.report();
            }
            return;
        }
    }) };
    DONE.store(true, Ordering::Relaxed);
    if let (true, Some(fs)) = (SAID_NO_VOLUME.load(Ordering::Relaxed) || SAID_READ_ONLY.load(Ordering::Relaxed), fs.as_ref()) {
        let label = fs.label();
        serial_println!(
            ":: PRTSCR-ST: writable volume arrived (source={} serial=0x{:08X} label={}) — running the deferred capture selftest ::{}",
            fs.source_name(),
            fs.volume_fingerprint().0,
            if label.is_empty() { "-" } else { label.as_str() }, st_on()
        );
    }

    let shot = match capture() {
        Ok(shot) => shot,
        Err(why) => {
            why.report();
            serial_println!(":: PRTSCR-ST: FAIL — the capture itself refused (line above) ::{}", st_on());
            return;
        }
    };
    shot.report_ok();

    // Read back through the block layer — the directory entry the volume actually holds, and the
    // file's own first and last bytes. Head and tail rather than the whole file: at 2880x1800 the
    // whole file is 15.5 MiB, and the three facts that matter are structural. A truncated write
    // cannot pass all three, because the size is the directory's own and the IEND is at the end.
    // PRTSCR-HOME: read back from the CAPTURE DIRECTORY the shot names, not the root — which is
    // itself part of what this selftest now proves. A file that landed anywhere else fails here.
    if shot.dir_cluster == NATIVE_DIR { native_readback(&shot); return; } let Some(fs) = fs.as_ref() else { serial_println!(":: PRTSCR-ST: FAIL — {} is a FAT shot and no FAT is mounted (the root turned native mid-run) ::{}", shot.name, st_on()); return; }; // SCREENSHOTFAT (B556): rung 0 mounts no FAT. VOLUMES (B366) M1: a native-root shot reads back through the mount table
    let (de, _, _) = match fs.locate_in_dir(shot.dir_cluster, &shot.name) {
        Ok(hit) => hit,
        Err(e) => {
            serial_println!(
                ":: PRTSCR-ST: FAIL — {} is not in {} after the write ({:?}) ::{}",
                shot.name, shot.dir, e, st_on()
            );
            return;
        }
    };
    if de.size as usize != shot.bytes {
        serial_println!(
            ":: PRTSCR-ST: FAIL — {} is {} bytes on disk, {} were written ::{}",
            shot.name, de.size, shot.bytes, st_on()
        );
        return;
    }
    let mut head: Vec<u8> = Vec::new();
    let mut tail: Vec<u8> = Vec::new();
    if fs.read_at(de.first_cluster(), de.size, 0, &mut head, 33).is_err()
        || fs.read_at(de.first_cluster(), de.size, de.size - 12, &mut tail, 12).is_err()
    {
        serial_println!(":: PRTSCR-ST: FAIL — {} could not be read back ::{}", shot.name, st_on());
        return;
    }
    let sig_ok = head.len() >= 33 && head[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let ihdr_ok = sig_ok && &head[12..16] == b"IHDR";
    let w = if ihdr_ok { u32::from_be_bytes([head[16], head[17], head[18], head[19]]) } else { 0 };
    let h = if ihdr_ok { u32::from_be_bytes([head[20], head[21], head[22], head[23]]) } else { 0 };
    let colour_ok = ihdr_ok && head[24] == 8 && head[25] == 2 && head[26] == 0 && head[28] == 0;
    let iend_ok = tail.len() == 12 && &tail[4..8] == b"IEND";
    let dims_ok = w == shot.width && h == shot.height;

    if sig_ok && ihdr_ok && colour_ok && dims_ok && iend_ok {
        serial_println!(
            ":: PRTSCR-ST: {}/{} on the medium — {} bytes, PNG signature OK, IHDR {}x{} depth 8 colour 2 non-interlaced, IEND OK -> PASS ::{}",
            shot.dir, shot.name, de.size, w, h, st_on()
        );
    } else {
        serial_println!(
            ":: PRTSCR-ST: FAIL — {} sig={} ihdr={} colour={} dims={}x{} (want {}x{}) iend={} ::{}",
            shot.name, sig_ok, ihdr_ok, colour_ok, w, h, shot.width, shot.height, iend_ok, st_on()
        );
    }
}

// ======================== PRTSCR-VOL — WHICH DISK, ON THE WIRE (orin 23) ========================
//
// **The gap this closes.** `mount_capture_target` above picks the capture target by two rungs, and
// until this block the wire never said which one won or what it landed on. That is fatal to the one
// experiment the ladder exists for: before USBREG (SO33) `drivers/block.rs`'s `USB_BLOCK_DEVICE` was
// ONE `Option<BlockDeviceInfo>` that every `publish_usb_geometry` OVERWROTE, so with two USB disks
// attached rung 2 mounted whichever enumerated LAST — and the verdict line
// `:: PRTSCR: SCREEN0.PNG 1920x1200 6912345 bytes -> OK ::` named no device at all. A FRIEND-DIFF
// positive control (a friend's stick attached AND the root refusing writes) could therefore produce
// a green capture that nobody could attribute to a disk. An experiment whose result cannot be read
// is not an experiment.
//
// **Two identity fields, and why these two.** `source` is the REGISTRY HANDLE the volume was reached
// through, spelled exactly as `BlockSource::name` and `block::source_census` spell it, so a
// PRTSCR line and a `handles=` census read as one vocabulary. `serial` is `BS_VolID` — the volume
// serial fixed at FORMAT time, `FatFs::volume_fingerprint`'s first field, which is the same identity
// the aarch64 UNAFS.ATR store binds its ACL rows to. The handle answers "which slot"; the serial
// answers "which disk", and only the pair survives the overwrite described above: two sticks share
// the `usb` handle and cannot share a serial.
//
// **Nothing here changes the ladder.** Not a rung, not an order, not a refusal. Every function below
// either reads a mounted `FatFs` or prints; the capture behaves exactly as it did at 600887c2.
//
// **Appended at the file TAIL on purpose.** A definition inserted higher up shifts every
// `panic::Location` below it and so changes bytes that have nothing to do with this arc; the format
// strings are the deliverable and they live at their call sites, which are edits in place.

/// PRTSCR-VOL — the identity of the volume a capture settled on.
///
/// `Copy` and two words wide, so every post-mount refusal can carry it without a clone and without
/// borrowing the `FatFs` a `Refusal` outlives.
#[derive(Clone, Copy)]
pub struct VolId {
    /// The registry handle, spelled as [`BlockSource::name`] spells it: `global`, `usb`, `sdhc`,
    /// `tegra-sd`.
    pub source: &'static str,
    /// `BS_VolID`, the serial fixed at format time — [`FatFs::volume_fingerprint`]'s first field.
    pub serial: u32,
}

/// PRTSCR-VOL — read a mounted volume's identity. Two field reads off the already-parsed BPB; no
/// I/O, so it is safe at every refusal site including the ones reached from a failing block layer.
fn vol_id(fs: &FatFs) -> VolId {
    VolId { source: fs.source_name(), serial: fs.volume_fingerprint().0 }
}

impl Shot {
    /// PRTSCR-VOL — **the capture verdict line, in one place.**
    ///
    /// The identity is appended as a SECOND `::`-delimited segment rather than folded into the
    /// first, because the first segment is what every scorer in the corpus keys on:
    /// `scorers-render9.sh` matches `/:: PRTSCR: SCREEN[0-9]+\.PNG [0-9]+x[0-9]+ [0-9]+ bytes -> OK
    /// ::/` (A17, :320 and :888) and `/:: PRTSCR: .* bytes -> OK ::/` (A36, :702), and both need
    /// `bytes -> OK ::` CONTIGUOUS. A field inserted before that `::` would have silently zeroed
    /// three census counters — a check that cannot fire, produced by a witness change.
    /// PRTSCR-HOME appends `dir=` to that SECOND segment for exactly the reason the paragraph above
    /// gives: the destination is now the interesting half of the verdict, and it still may not sit
    /// between `bytes` and `-> OK ::`. A reader gets the full on-disk path — the user's own folder,
    /// in the 8.3 spelling the medium actually holds — beside the disk it landed on.
    pub fn report_ok(&self) {
        serial_println!(
            ":: PRTSCR: {} {}x{} {} bytes -> OK :: source={} serial=0x{:08X} dir={} bytes_written={} chunks={} kind={} rect={},{},{}x{} ::",
            self.name,
            self.width,
            self.height,
            self.bytes,
            self.vol.source,
            self.vol.serial,
            self.dir,
            self.bytes,
            self.chunks,
            kind_name(self.kind),
            self.rx,
            self.ry,
            self.width,
            self.height
        );
    }
}

/// PRTSCR-VOL — a rung's decline reason: `(shape code, wire token)`. The code exists only so
/// [`vol_declined`] can tell "the same decline again" from "a DIFFERENT decline" without allocating
/// or comparing strings; the token is what the operator reads.
type VolReason = (u32, &'static str);

/// Rung 1 mounted and vetoed writes (the rMBP's SDHC-4c boot medium, and the FRIEND-DIFF control).
const VOL_R_READONLY: VolReason = (1, "read-only");
/// Rung 1 did not mount at all — storage has not enumerated yet, or there is no FAT volume.
const VOL_R_NOVOLUME: VolReason = (2, "no-volume");
/// Rung 2: no USB geometry is published, so there is no stick to try.
const VOL_R_ABSENT: VolReason = (3, "absent");
/// Rung 2: geometry is published but the FAT mount through the USB handle failed.
const VOL_R_MOUNTFAIL: VolReason = (4, "mount-failed");
/// Rung 2: it mounted and then vetoed writes. Unreachable today (`BlockSource::Usb`'s `write_veto`
/// is `None`) and kept because the ladder asks the live predicate rather than assuming it.
const VOL_R_VETOED: VolReason = (5, "write-vetoed");

/// PRTSCR-VOL — the last decline SHAPE announced, `(rung1 code << 8) | rung2 code`; `0` means
/// nothing is outstanding. Reset by [`vol_mounted`], so a target that arrives and later goes away
/// announces the new decline instead of being swallowed by a latch from the previous episode.
static VOL_DECLINED: AtomicU32 = AtomicU32::new(0);

/// PRTSCR-VOL — **the witness the ladder owed: which rung took the capture, and which disk.**
///
/// Printed once per successful mount, which is once per capture (`Job::begin`) plus once per
/// `selftest_once` that reaches a writable volume — not per slice and not per service pass.
///
/// `label` comes from `FatFs::label_raw` and `fs::bootdisk::sanitize_label`, the SAME pair the home
/// soil mount uses, so `/volumes/<name>` and this line cannot come to disagree about what a disk is
/// called; an unnamed volume reads `Untitled` rather than blank. `label_raw` prefers the root
/// directory's `ATTR_VOLUME_ID` entry, so this costs a short root walk — a handful of sector reads
/// against the several hundred a capture already spends — and a read error falls back to the BPB
/// field rather than failing the mount.
///
/// `rw=` is read from the live `write_veto()` and not asserted: it reads `yes` on this line by
/// construction today, because both rungs return only after that predicate answered `None`. It is
/// printed anyway so that the day a rung grows a writable-but-restricted arm, the wire says so
/// instead of the line quietly continuing to mean something else.
fn vol_mounted(rung: u8, fs: &FatFs) {
    VOL_DECLINED.store(0, Ordering::Relaxed);
    let id = vol_id(fs);
    let (label, _altered) = crate::fs::bootdisk::sanitize_label(&fs.label_raw());
    serial_println!(
        ":: PRTSCR-VOL: rung={} source={} serial=0x{:08X} label={} rw={} -> MOUNTED ::",
        rung,
        id.source,
        id.serial,
        label,
        if fs.write_veto().is_none() { "yes" } else { "no" }
    );
}

/// PRTSCR-VOL — both rungs declined: name what each one said, beside the refusal the caller reports.
///
/// Said once per DECLINE SHAPE, not once per call, and that distinction is the whole reason the
/// codes exist: `selftest_once` calls `mount_capture_target` on every storage-ready pass while it
/// waits, so a per-call line would bury the log — while a plain "said once" latch would hide the
/// transition that matters most on the bench, `no-volume/absent` (nothing plugged in yet) becoming
/// `read-only/absent` (the boot medium is up and refuses) becoming `read-only/mount-failed` (a stick
/// arrived and its filesystem would not mount). Each of those speaks; a repeat of the same one does
/// not.
fn vol_declined(r1: VolReason, r2: VolReason) {
    let shape = (r1.0 << 8) | r2.0;
    if VOL_DECLINED.swap(shape, Ordering::Relaxed) == shape {
        return;
    }
    serial_println!(
        ":: PRTSCR-VOL: rung=none rung1={} rung2={} -> NO TARGET ::",
        r1.1,
        r2.1
    );
}

// ======================= PRTSCR-HOME — A CAPTURE BELONGS TO A USER (SCRSHOT) =======================
//
// Peter, 2026-09-13: "screenshots should be saved to a user's ~/Pictures/Screenshots", and — on the
// no-session half — "do not hack screenshots to make it work right before multi-user is in."
//
// The module note at this file's head carries the argument in full: the 8.3 table, why `Screenshots`
// is written `SCRSHOTS`, and why a capture with no session is REFUSED rather than given a shared
// folder. This block is the mechanism, appended at the TAIL for the reason PRTSCR-VOL states — a
// definition inserted higher up shifts every `panic::Location` below it.
//
// ⚠ THIS BLOCK READS `fs::users` AND WRITES NOTHING THERE. `whoami` and `home_of` are already public
// and are the whole of the interface; the user store, the session record and `/home/<name>`'s
// creation at first login all stay `fs/users.rs`'s business.

/// PRTSCR-HOME — a directory this capture path needs, in BOTH spellings the FAT layer requires:
/// `(what we LOOK UP, what we CREATE)`.
///
/// The lookup spelling is what a human wrote, and `DirEntry::eq_name` (`fs/fat.rs:190`) matches it
/// against a VFAT long name as readily as against an 8.3 short name — so a folder made on another
/// machine is found and adopted with its own spelling intact. The create spelling is only ever used
/// when the lookup came back `NotFound`, and it must satisfy `format_83` (`fs/fat.rs:325`) or
/// `create_dir` refuses it with `FatError::Unsupported`.
///
/// SCRSHOT-DESKTOP (R60) left exactly one value of this type and its two fields are now EQUAL —
/// see [`DIR_CAPTURE`], which is the whole reason the pair survives at all.
type DirName = (&'static str, &'static str);

/// SCRSHOT-DESKTOP (R60) — **the capture's leaf directory, and it is the THEME's word, not this
/// module's.** `crate::video::theme::CAPTURE_DIR` = `Desktop` under CRISPY; a Windows-shaped theme
/// will answer differently and nothing here changes when it does.
///
/// **BOTH FIELDS ARE THE SAME STRING, and that is the point of the move.** `Pictures`/`Screenshots`
/// needed a two-spelling table because `Screenshots` is eleven characters and `format_83` returns
/// `None` for it, so the folder we LOOKED UP could never be the folder we CREATED (`SCRSHOTS`).
/// `Desktop` is SEVEN characters — a legal 8.3 base exactly as written — so the lookup spelling and
/// the create spelling are one word and the alias table is GONE rather than re-pointed. What lands
/// on the medium is `DESKTOP` because `format_83` upcases what it stores, not because anything here
/// upcases it; [`path_for_home`] renders that upcase for the witness through the same fold it
/// already applies to the home's own components, so there is no second spelling to keep in sync.
///
/// The 8.3 legality of the theme's word is NOT const-asserted (a compile error is not a red run):
/// [`dir_fixture`] measures it on the wire every boot, and pointing `theme::CAPTURE_DIR` at a name
/// `format_83` refuses is that fixture's go-red.
const DIR_CAPTURE: DirName =
    (crate::video::theme::CAPTURE_DIR, crate::video::theme::CAPTURE_DIR);

/// PRTSCR-HOME — nobody is logged in. The ordinary state of every board today: the login screen does
/// not open at boot (SO43).
const WHY_NO_SESSION: &str = "no-session";
/// PRTSCR-HOME — **this image has no user store at all.** `fs/users.rs` is `#[cfg(feature = "login")]`
/// (`fs/mod.rs:105`) and `login` is not a default feature, so on an ordinary build there is not only
/// no session — there is no machinery that could ever open one, and `whoami`/`home_of` do not exist
/// to be called. A separate token from `no-session` because they are genuinely different facts and
/// an operator reading the wire deserves to know which one they have: `no-session` is answered by
/// logging in, `no-login-built` is answered by building with `UNAOS_LOGIN=1`.
const WHY_NO_LOGIN: &str = "no-login-built";
/// PRTSCR-HOME — a session names a user the store has no row for. `home_of` answers `None`; we
/// refuse rather than invent a home for a principal the store does not know.
const WHY_UNKNOWN_USER: &str = "unknown-user";
/// PRTSCR-HOME — the row's home path is not one this FAT layer can walk: empty, or deeper than
/// [`DIR_DEPTH_MAX`] leaves room for. Refused for the same reason as the other two — a destination
/// we cannot state exactly is one we must not write to.
const WHY_BAD_HOME: &str = "bad-home";

/// PRTSCR-HOME — the most directory components a capture path may have, home and the two leaves
/// together. A home is `/home/<name>` (two components) on every row this store can hold, so eight is
/// slack, not a limit anyone meets; it exists so the walk is bounded by construction rather than by
/// the shape of data read off a disk.
const DIR_DEPTH_MAX: usize = 8;

/// PRTSCR-HOME — how many bytes of the resolved path the witness line prints.
///
/// The walk itself is never truncated; only the RENDERING is. An adopted long name can be up to
/// `LNAME_MAX` (768) bytes (`fs/fat.rs:114`), and two of those would put ~1.5 KB on one serial line —
/// against this module's standing rule that a capture's witness is bounded (the SLICE_LINES_MAX
/// discipline: evidence, not a progress bar). Components are appended whole, so a clipped path
/// always ends at a component boundary and never mid-character.
const DIR_PATH_MAX: usize = 120;

/// PRTSCR-HOME — the destination a capture has been resolved to, before any volume is touched.
///
/// Holds the session's user name and that user's home path by VALUE (inline arrays, no allocation),
/// so the `fs::users` locks are taken once, at the top of [`Job::begin`], and never again for the
/// seconds a sliced capture runs. A logout mid-capture therefore cannot move a capture already in
/// flight — it lands in the folder it was opened for, which is the only answer that is not a race.
struct DirPlan {
    user: [u8; USER_NAME_MAX],
    user_len: usize,
    home: [u8; USER_HOME_MAX],
    home_len: usize,
}

/// PRTSCR-HOME — `fs::users::NAME_MAX` and `HOME_MAX`, MIRRORED, and the mirror is not a choice.
///
/// `fs/users.rs` is `#[cfg(feature = "login")]` (`fs/mod.rs:105`), so on an ordinary build the
/// module does not exist and its constants cannot be named — while [`DirPlan`] has to have a size in
/// every build. Mirroring is the only way to write the type down.
///
/// A mirror is a drift hazard, so it carries its own enforcer: the `const` block below fails the
/// BUILD — not a test, not a gate someone has to remember — the moment a `login` image's real
/// constants stop matching these. That is the whole cost of the mirror paid at compile time, on
/// exactly the configuration where the two are both visible.
const USER_NAME_MAX: usize = 8;
const USER_HOME_MAX: usize = 32;

#[cfg(feature = "login")]
const _: () = {
    assert!(USER_NAME_MAX == crate::fs::users::NAME_MAX);
    assert!(USER_HOME_MAX == crate::fs::users::HOME_MAX);
};

/// PRTSCR-HOME — the open session's user name, or `None`. The `not(login)` arm is not a stub that
/// fakes an answer: an image with no user store HAS no session, and saying `None` is the truth.
#[cfg(feature = "login")]
fn session_user(out: &mut [u8; USER_NAME_MAX]) -> Option<usize> {
    crate::fs::users::whoami(out)
}
#[cfg(not(feature = "login"))]
fn session_user(_out: &mut [u8; USER_NAME_MAX]) -> Option<usize> {
    None
}

/// PRTSCR-HOME — that user's home path from the store, or the reason there is not one.
#[cfg(feature = "login")]
fn home_lookup(name: &[u8], out: &mut [u8; USER_HOME_MAX]) -> Result<usize, Refusal> {
    crate::fs::users::home_of(name, out).ok_or(Refusal::NoSession(WHY_UNKNOWN_USER))
}
#[cfg(not(feature = "login"))]
fn home_lookup(_name: &[u8], _out: &mut [u8; USER_HOME_MAX]) -> Result<usize, Refusal> {
    Err(Refusal::NoSession(WHY_NO_LOGIN))
}

impl DirPlan {
    /// The session user's name. Always valid UTF-8: `users::name_ok` admits only `[a-z0-9_-]`.
    fn user_str(&self) -> &str {
        core::str::from_utf8(&self.user[..self.user_len]).unwrap_or("?")
    }

    /// The user's home path as the store spells it (`/home/<name>`).
    fn home_str(&self) -> &str {
        core::str::from_utf8(&self.home[..self.home_len]).unwrap_or("/")
    }
}

/// PRTSCR-HOME — **decide the destination, touching nothing.**
///
/// Pure with respect to the machine: no volume, no panel, no I/O, no globals beyond the user store
/// this reads through its own accessor. That is deliberate and it is what lets [`dir_fixture`] prove
/// both arms on a board with no filesystem attached at all.
///
/// `None` is the ordinary case and it is a REFUSAL, not a default. See the module note.
fn plan_dir(user: Option<&[u8]>) -> Result<DirPlan, Refusal> {
    let name = user.ok_or(Refusal::NoSession(WHY_NO_SESSION))?;
    if name.is_empty() || name.len() > USER_NAME_MAX {
        return Err(Refusal::NoSession(WHY_UNKNOWN_USER));
    }
    let mut home = [0u8; USER_HOME_MAX];
    // `home_of` is the store's own accessor for this and it is already public — the brief's
    // instruction and the right seam: the home a capture uses is the home the login created, read
    // from the row rather than re-derived here from a convention that could drift.
    let home_len = home_lookup(name, &mut home)?;
    if home_len == 0 {
        return Err(Refusal::NoSession(WHY_BAD_HOME));
    }
    let mut user = [0u8; USER_NAME_MAX];
    user[..name.len()].copy_from_slice(name);
    Ok(DirPlan { user, user_len: name.len(), home, home_len })
}

/// PRTSCR-HOME — [`plan_dir`] for the session that is actually open right now.
///
/// An image built WITHOUT the user store answers [`WHY_NO_LOGIN`] rather than [`WHY_NO_SESSION`] —
/// the same refusal, a different and more useful sentence, because the two are cured by different
/// things (logging in, versus building with `UNAOS_LOGIN=1`).
fn live_plan() -> Result<DirPlan, Refusal> {
    if !cfg!(feature = "login") {
        return Err(Refusal::NoSession(WHY_NO_LOGIN));
    }
    let mut nb = [0u8; USER_NAME_MAX];
    match session_user(&mut nb) {
        Some(n) => plan_dir(Some(&nb[..n])),
        None => plan_dir(None),
    }
}

/// PRTSCR-HOME — the on-disk path a home resolves to, in the spelling the CREATE path would use.
///
/// SCRSHOT-DESKTOP (R60): `/home/una` -> `HOME/UNA/DESKTOP`. Uppercase because `format_83` upcases
/// every byte it stores, so this is what a reader of the medium sees — not a presentation choice
/// made here. The LEAF goes through the SAME upcase fold as the home's own components rather than
/// being a pre-uppercased literal, which is what keeps `theme::CAPTURE_DIR` the single place the
/// destination is written down: there is no second spelling that could drift from it.
///
/// Pure and volume-free, which is the point: it is the 8.3 mapping stated as a function, so the
/// fixture can assert the mapping itself rather than assert that a directory appeared somewhere.
fn path_for_home(home: &str) -> String {
    let mut out = String::new();
    for c in home.split('/').chain(core::iter::once(DIR_CAPTURE.1)) {
        if c.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('/');
        }
        for b in c.bytes() {
            out.push(b.to_ascii_uppercase() as char);
        }
    }
    out
}

/// PRTSCR-HOME — append one resolved component to the witness path, respecting [`DIR_PATH_MAX`].
///
/// Returns nothing and can fail at nothing: a path too long to print is still a path we walked
/// correctly, so the ONLY consequence is an elision mark on the witness line.
fn path_push(path: &mut String, comp: &str) {
    // The elision mark is its own terminator: once it is there the path is final, so a deeper
    // component cannot append after it and the mark is printed exactly once.
    if path.ends_with('…') {
        return;
    }
    if path.len() + 1 + comp.len() > DIR_PATH_MAX {
        path.push_str("/…");
        return;
    }
    if !path.is_empty() {
        path.push('/');
    }
    path.push_str(comp);
}

/// PRTSCR-HOME — **walk to the user's `Pictures/Screenshots` on `fs`, creating what is absent.**
///
/// Returns the leaf directory's first cluster (what [`next_free_name`] and `create_in_dir` take) and
/// its path as the medium actually spells it.
///
/// Three properties this is built for, in the order they matter:
///
///  * **Look up before you create, every component.** The lookup uses the LONG spelling, and
///    `eq_name` matches a VFAT long name as happily as an 8.3 short name — so a stick that already
///    carries a real `Pictures/Screenshots` is ADOPTED, with its own spelling, and nothing new is
///    written. Only a genuinely absent component is created, and then in 8.3.
///  * **`create_dir`'s crash order is the one we want and we do not second-guess it.** It zero-fills
///    and `.`/`..`-initialises the child BEFORE linking the parent, and publishes the child cluster
///    into the parent entry LAST (`fs/fat.rs:3558`) — the same shape as `write_grow`'s SAFE ORDER.
///    A boot cut inside this leaves either no entry or a valid empty directory, never an entry
///    pointing at an uninitialised cluster. That is why creating directories here needs no new
///    crash-consistency machinery: the FAT layer already owns it.
///  * **A non-directory in the way is a refusal, not a surprise.** A FILE called `Pictures` makes the
///    path unwalkable; we say so and write nothing rather than picking somewhere else to put the
///    capture. Same for a directory entry whose first cluster is 0 — a malformed or root-like entry
///    the walk cannot descend into.
///
/// Cost: one `locate_in_dir` per component on the common path (three or four bounded directory
/// walks) and nothing at all after the first capture, once the folders exist.
fn ensure_capture_dir(fs: &FatFs, plan: &DirPlan) -> Result<(u32, String), Refusal> {
    // The components, home first and the two fixed leaves last. Built into a fixed array rather than
    // chained iterators so the depth bound is visible and enforced before the walk starts.
    // The element type is `(&str, &str)` and NOT [`DirName`] on purpose: the home components are
    // borrowed out of `plan`, which outlives this walk, while the two leaves are `'static`. Letting
    // the array take the SHORTER lifetime is what lets both kinds sit in it with no cast at all.
    let mut comps: [(&str, &str); DIR_DEPTH_MAX] = [("", ""); DIR_DEPTH_MAX];
    let mut n = 0usize;
    for c in plan.home_str().split('/') {
        if c.is_empty() {
            continue;
        }
        if n + 1 >= DIR_DEPTH_MAX {
            dir_refused(plan, "", c, "home too deep");
            return Err(Refusal::NoSession(WHY_BAD_HOME));
        }
        comps[n] = (c, c);
        n += 1;
    }
    if n == 0 {
        dir_refused(plan, "", "", "empty home path");
        return Err(Refusal::NoSession(WHY_BAD_HOME));
    }
    // SCRSHOT-DESKTOP (R60): ONE leaf where PRTSCR-HOME had two. The depth guard above moved from
    // `n + 2` to `n + 1` with it — a bound that still described a two-leaf walk would have left one
    // component of slack nothing uses, which is the kind of stale arithmetic a later reader has to
    // re-derive to trust.
    comps[n] = cur_leaf(); // GLASSEYES (B343): the named leaf while a state shot holds the door (the theme's word too since PRTSCR4), else the theme's word
    n += 1;

    let mut cluster = 0u32; // the volume root, on every FAT kind here
    let mut created = 0u32;
    let mut path = String::new();
    for i in 0..n {
        let (look, make) = comps[i];
        let found = busy_retry(|| match fs.locate_in_dir(cluster, look) {
            Ok(hit) => Ok(Some(hit)),
            Err(FatError::NotFound) => Ok(None),
            Err(e) => Err(e),
        });
        match found {
            Ok(Some((de, _, _))) => {
                if !de.is_dir {
                    dir_refused(plan, &path, look, "a file is in the way");
                    return Err(Refusal::Fat(
                        vol_id(fs),
                        "capture directory (a file of that name is in the way)",
                        FatError::Unsupported,
                    ));
                }
                if de.first_cluster() == 0 {
                    dir_refused(plan, &path, look, "0-cluster directory entry");
                    return Err(Refusal::Fat(
                        vol_id(fs),
                        "capture directory (malformed 0-cluster entry)",
                        FatError::BadChain,
                    ));
                }
                cluster = de.first_cluster();
                // The spelling the MEDIUM holds — the long name when there is one, else the 8.3
                // short name. So the witness reports what an operator will actually see on the disk.
                path_push(&mut path, de.name());
            }
            Ok(None) => {
                match busy_retry(|| fs.create_dir(cluster, make)) {
                    Ok((de, _, _)) => {
                        cluster = de.first_cluster();
                        created += 1;
                        path_push(&mut path, make);
                    }
                    Err(e) => {
                        dir_refused(plan, &path, make, fat_errno(e));
                        return Err(Refusal::Fat(vol_id(fs), "capture directory create", e));
                    }
                }
            }
            Err(e) => {
                dir_refused(plan, &path, look, fat_errno(e));
                return Err(Refusal::Fat(vol_id(fs), "capture directory lookup", e));
            }
        }
    }

    // THE witness: one bounded line per capture, naming the destination and why it was chosen.
    // Printed from `Job::begin`'s call, so it is once per capture and never once per slice.
    //
    // SCRSHOT-DESKTOP (R60) added `theme=` and `dir=` and did NOT add a second line, for the reason
    // this module states everywhere: a capture's witness is bounded evidence, not a feed. `theme=`
    // is the load-bearing new field — `dir=/home/una/Desktop` alone cannot be told from a
    // Windows-shaped theme that happens to agree, and the reader's question the day a second theme
    // lands is WHICH TABLE ANSWERED. `dir=` is the destination as the USER would say it (their own
    // home, the theme's word); `path=` stays what the MEDIUM spells (upcased, or an adopted long
    // name), and the two differing is the 8.3 mapping being visible rather than inferred.
    // `created=` counts components this walk made: `0` means every one of them was adopted.
    serial_println!(
        ":: PRTSCR-DIR: theme={} user={} home={} dir={}/{} path={} created={} reason=session -> RESOLVED ::",
        crate::video::theme::NAME,
        plan.user_str(),
        plan.home_str(),
        plan.home_str(),
        cur_leaf().0,
        path,
        created
    );
    Ok((cluster, path))
}

/// PRTSCR-HOME — the witness line for a destination that could NOT be resolved, naming the component
/// the walk stopped at. The caller still returns a [`Refusal`], whose own line carries the errno and
/// the volume identity; this one carries the PATH, which no `Refusal` variant has room for.
/// SCRSHOT-DESKTOP (R60): this is where `format_83`'s OWN VERDICT on the theme's word reaches the
/// wire. A `CAPTURE_DIR` the short-name decider refuses comes back from `create_dir` as
/// `FatError::Unsupported` and lands here as `at=<the word> (unsupported)` with nothing written —
/// no cluster leaked, `create_dir` validates before it allocates (`fs/fat.rs:3562`). It needs a
/// session and a writable volume to be reached, which no `./arroyo test` lane has; the volume-free
/// half of the same claim is [`dir_fixture`]'s, and it runs on every board.
fn dir_refused(plan: &DirPlan, path: &str, at: &str, why: &str) {
    serial_println!(
        ":: PRTSCR-DIR: theme={} user={} home={} path={} at={} -> REFUSED ({}) — nothing written ::",
        crate::video::theme::NAME,
        plan.user_str(),
        plan.home_str(),
        if path.is_empty() { "-" } else { path },
        if at.is_empty() { "-" } else { at },
        why
    );
}

/// PRTSCR-HOME — **the fixture, and it proves BOTH paths.**
///
/// One-shot, from [`service`], on a pass where nothing else is happening. It costs one relaxed load
/// per service pass once it has run, which is why it sits beside `PENDING`'s own load rather than
/// behind a knob: the no-session refusal is the behaviour EVERY board has today, and a gate that
/// only runs when someone remembers a knob would not have measured it once.
///
/// **Arm A — a resolved user home, and SCRSHOT-DESKTOP's destination (R60).** Three claims on one
/// line, because they fail for three different reasons and a reader must be able to tell which:
///
///  * **the DESTINATION is the one Peter ruled** — `/home/una` resolves to `HOME/UNA/DESKTOP`.
///    `FIX_WANT` is a LITERAL and is deliberately not derived from `theme::CAPTURE_DIR`: a want
///    computed from the value under test asserts nothing, and R60 named this folder by name;
///  * **the theme is named on the wire** — `theme=crispy dir=/home/una/Desktop`, so the day a
///    Windows-shaped theme lands, a log says which table answered rather than leaving the
///    destination to be matched against a guess;
///  * **the theme's word is a legal 8.3 SHORT NAME** — `legal83=`, the NECESSARY condition
///    `format_83` (`fs/fat.rs:325`) imposes: one component, no dot, base `1..=8`. It is stated here
///    and not delegated because `format_83` is private to `fs/fat.rs` and this arc does not touch
///    that file; the SUFFICIENT proof is the decider's own answer, which rides [`dir_refused`]'s
///    `-> REFUSED (unsupported name)` line on any lane that has a session and a writable volume.
///
/// Volume-free, so it runs on a board with no filesystem — which is exactly the board `./arroyo
/// test` gives us, and the reason this is the arm the wc lane can actually score.
///
/// **GO RED — point [`crate::video::theme::CAPTURE_DIR`] at a name `format_83` refuses.** Restoring
/// the pre-R60 `"Screenshots"` does both halves at once: the rendered path becomes
/// `HOME/UNA/SCREENSHOTS`, which is not `FIX_WANT`, and `legal83=false` names WHY that folder could
/// never have been created — the same eleven characters PRTSCR-HOME's alias table existed for.
/// Dropping the upcase in [`path_for_home`] reds it the other way, on the path alone.
///
/// **Arm B — no session refuses, and writes nothing.** Two assertions, because the line and the
/// silence are different claims: [`plan_dir`]`(None)` must be `Err(NoSession)` with the `no-session`
/// token, AND — when this machine genuinely has no session, the case today — the REAL [`capture`]
/// must refuse with that same variant while the capture census does not move. The second is what
/// makes "zero bytes written" measured rather than argued: `CAPTURES` is incremented only on a
/// written file, and the refusal is returned from `Job::begin`'s first statement, ahead of the name,
/// the volume and any directory entry. GO RED by giving `plan_dir` a fallback destination for
/// `None` — the shared-folder hack Peter refused — which turns the `Err` assertion false and the
/// capture into an attempted write; that is the mutation this arm exists to catch.
pub fn dir_fixture() { static QB2: AtomicBool = AtomicBool::new(false); if crate::tests::defer_fast("prtscrdir", dir_fixture, &QB2) { return; } // QUIETBOOT2 (B325, R80): a boot fixture — `tests prtscrdir` fires it.
    static DONE: AtomicBool = AtomicBool::new(false);
    // A relaxed load in steady state; the RMW happens exactly once, on the first pass.
    if DONE.load(Ordering::Relaxed) || DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    // B70 — the in-flight door, counted (HERE, not in `selftest_once`: that one is behind the `prtscrst`
    // feature and this fixture runs on every leg that services the door): hold the door shut, present a pending request to `service`,
    // and read the census before and after. Needs no session and no volume, so it runs on every leg
    // that services the door; every latch it touches is put back. The nested `service()` re-enters
    // `dir_fixture` and returns at once (DONE is already set). Go-red by mutation: the door's
    // `refuse(..)` reverted to a bare `.report()` reads `counted=0`.
    static INFLIGHT_DONE: AtomicBool = AtomicBool::new(false);
    if !INFLIGHT_DONE.swap(true, Ordering::AcqRel) {
        let (_, _, r0) = census();
        let was_in_flight = IN_FLIGHT.swap(true, Ordering::AcqRel);
        let was_pending = PENDING.swap(true, Ordering::AcqRel);
        let was_said = DEFERRED_SAID.swap(false, Ordering::AcqRel);
        let was_slicing = SLICING.load(Ordering::Relaxed);
        if !was_slicing {
            service_owed(); // QUEUESLEEP2 (B557): the fixture drives the body past the one-load door
        }
        let (_, _, r1) = census();
        IN_FLIGHT.store(was_in_flight, Ordering::Release);
        PENDING.store(was_pending, Ordering::Release);
        DEFERRED_SAID.store(was_said, Ordering::Release);
        serial_println!(
            ":: PRTSCR-REFUSE: inflight door -> named=1 counted={} slicing={} -> {} ::",
            r1.wrapping_sub(r0), was_slicing as u8,
            if !was_slicing && r1.wrapping_sub(r0) == 1 { "PASS" } else if was_slicing { "SKIP" } else { "FAIL" }
        );
    }
    // PRTSCR-HOME: a capture belongs to a user, so this selftest cannot run before one exists. That
    // is a WAIT of exactly the shape the two below already are — announced once, never latched, and
    // it ends the moment a session opens (SO43's login screen at boot, or the `login` verb). It is
    // deliberately NOT a FAIL: on every board today there is no session at boot, and a permanent red
    // that means "the feature is correct and nothing has exercised it" is a broken instrument.
    //
    // It is also FIRST, ahead of the mount, so a no-session boot leaves one line and never churns
    // the PRTSCR-VOL ladder's decline witness on every storage-ready pass.

    // --- Arm A: the destination R60 named, and the 8.3 mapping it goes through -----------------
    const FIX_HOME: &str = "/home/una";
    // SCRSHOT-DESKTOP (R60): a LITERAL, not `path_for_home`'s own inputs. See the doc block.
    const FIX_WANT: &str = "HOME/UNA/DESKTOP";
    let leaf = DIR_CAPTURE.0;
    let got = path_for_home(FIX_HOME);
    // The necessary condition `format_83` imposes on a directory name, restated because that
    // function is private to `fs/fat.rs` and this arc leaves that file alone. Every clause is one
    // the decider's own body enforces: a base of 1..=8 bytes, no dot (a dotted name is a base plus
    // an extension and a DIRECTORY has neither), and no path separator (one component, or the walk
    // in `ensure_capture_dir` would be creating a folder whose name contains a `/`).
    let legal83 = !leaf.is_empty()
        && leaf.len() <= 8
        && !leaf.contains('.')
        && !leaf.contains('/')
        && !leaf.contains('\\');
    serial_println!(
        ":: PRTSCR-DIR-FIX: theme={} dir={}/{} home={} -> {} (want {}; \"{}\" is {} chars and the FAT create path is 8.3 ONLY, so legal83 is the necessary condition format_83 imposes and the decider's own verdict rides the PRTSCR-DIR REFUSED line) legal83={} -> {} ::",
        crate::video::theme::NAME,
        FIX_HOME,
        leaf,
        FIX_HOME,
        got,
        FIX_WANT,
        leaf,
        leaf.len(),
        legal83,
        if got == FIX_WANT && legal83 { "PASS" } else { "FAIL" }
    );

    // --- Arm B: no session refuses, and nothing is written ------------------------------------
    let planned_none = match plan_dir(None) {
        Err(Refusal::NoSession(w)) => w == WHY_NO_SESSION,
        _ => false,
    };
    let (_, before, _) = census();
    // Only drive a REAL capture when this machine has no session. If one is open — LOGINBOOT's
    // screen has landed and someone logged in — a boot-time fixture must not help itself to the
    // operator's panel and write a file nobody asked for, so the live leg is skipped and said to be
    // skipped. The pure assertion above still holds the refusal contract in that case.
    let live = live_plan();
    let (live_refused, live_token) = match live {
        Err(Refusal::NoSession(why)) => match capture() {
            Err(Refusal::NoSession(w2)) => (true, w2),
            Err(_) => (false, why),
            Ok(_) => (false, why),
        },
        Err(_) => (false, "other-refusal"),
        Ok(_) => (true, "session-open-live-leg-skipped"),
    };
    let (_, after, _) = census();
    let wrote_nothing = after == before;
    serial_println!(
        ":: PRTSCR-DIR-FIX: no session -> REFUSED reason={} plan_none={} live={} captures {}->{} bytes=0 (no name chosen, no volume touched, no directory entry made) -> {} ::",
        WHY_NO_SESSION,
        planned_none,
        live_token,
        before,
        after,
        if planned_none && live_refused && wrote_nothing { "PASS" } else { "FAIL" }
    );
}

// ================================ GLASSEYES (rmbp-ledger B343) — THE NAMED STATE SHOT ================================
// `shot <state>` (video/shotmask.rs) needs a DETERMINISTIC file — `/home/<u>/Desktop/<STEM>.PNG` (PRTSCR4: was `Shots`), the same name every
// boot, so the bench can pull it and EYES can score it against a golden — through THIS capture, not a second one.
// So the job takes a named override: while [`capture_named`] holds the door, `Job::begin` reads [`NAMED`] for the
// leaf (instead of `theme::CAPTURE_DIR`) and the file name (instead of the never-overwrite ladder), and the old
// file of that name is REPLACED ([`named_replace`]) — a state shot is a fixture's output, not a user's capture.
// Everything else — the panel door, the PRTSCR-VOL ladder, the session refusal, the streaming encoder, the mount
// table write, the SHOTZIP/SHOTMOUNT witness — is the unchanged job. [`NAMED`] is set and cleared INSIDE the
// [`IN_FLIGHT`] door, so a Print Screen job opened by `service` can never see it.

/// GLASSEYES — `(leaf directory, 8.3 file name)` of the named capture in flight, or `None`.
static NAMED: Mutex<Option<(&'static str, String)>> = Mutex::new(None);

/// GLASSEYES — the named override, cloned (read, never taken: `begin` and `ensure_capture_dir` both ask).
fn named() -> Option<(&'static str, String)> {
    NAMED.lock().clone()
}

/// GLASSEYES — the capture directory's leaf for the capture in flight: the named leaf, else the theme's word.
fn cur_leaf() -> DirName {
    match NAMED.lock().as_ref() {
        Some((leaf, _)) => (*leaf, *leaf),
        None => DIR_CAPTURE,
    }
}

/// GLASSEYES — free `name` in `dir` for a named shot: unlink it through the mount table (where the job writes
/// first), then delete any FAT-direct copy on the capture target (where the fallback writes). A file that is
/// still there after both is a refusal — `create_in_dir` does not de-duplicate, so writing anyway would leave
/// two entries of one name.
fn named_replace(a: &Actor, fs: &FatFs, dir: u32, plan: &DirPlan, name: &str) -> Result<String, Refusal> {
    let vpath = alloc::format!("{}/{}/{}", plan.home_str(), cur_leaf().0, name);
    let _ = a.unlink(&vpath);
    let located = busy_retry(|| match fs.locate_in_dir(dir, name) {
        Ok(hit) => Ok(Some(hit)),
        Err(FatError::NotFound) => Ok(None),
        Err(e) => Err(e),
    });
    match located {
        Ok(None) => Ok(String::from(name)),
        Ok(Some((de, lba, off))) => match busy_retry(|| fs.delete_located(lba, off, de.first_cluster())) {
            Ok(_) => Ok(String::from(name)),
            Err(e) => Err(Refusal::Fat(vol_id(fs), "named shot (replace the old file)", e)),
        },
        Err(e) => Err(Refusal::Fat(vol_id(fs), "capture directory lookup", e)),
    }
}

/// GLASSEYES — capture the whole panel to `<home>/<leaf>/<name>`, replacing a file of that name. Synchronous,
/// under the same [`IN_FLIGHT`] door as [`capture`]; `name` must be 8.3 (the FAT fallback's create rule).
pub fn capture_named(leaf: &'static str, name: &str) -> Result<Shot, Refusal> {
    if IN_FLIGHT
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return Err(Refusal::InFlight);
    }
    *NAMED.lock() = Some((leaf, String::from(name)));
    let verdict = capture_inner();
    *NAMED.lock() = None;
    END.free();
    IN_FLIGHT.store(false, Ordering::Release);
    verdict
}

/// GLASSEYES — the open session's home (`/home/<name>`), or the same refusal a capture would give.
pub fn session_home() -> Result<String, Refusal> {
    live_plan().map(|p| String::from(p.home_str()))
}

// ── VOLUMES (rmbp-ledger B366) M1 — the capture folder lives where `/home` lives ─────────────────
//
// Flight 22 (Peter, item 4): "a duplicate home dir is created on the fat boot partition". The wire
// named the creator: `PRTSCR-DIR … path=home/una/Desktop created=3` then `SHOTMOUNT: via=fat … -> FAIL`.
// [`ensure_capture_dir`] walks the FAT capture TARGET (the boot partition) and mints `HOME/<u>/Desktop`
// there, while the session's `/home/<u>` is on the UnaFS root — so the mount-table create of
// `/home/<u>/Desktop/<name>` had no parent and the bytes fell back to the FAT copy. The user store
// already decides the home's medium through the mount table (`users::ensure_home_native`); the capture
// now asks the same question the same way: on a native root the folder is created THROUGH THE MOUNT
// TABLE, the name is chosen against that directory, and the FAT is never walked. A FAT-only card keeps
// the walk below verbatim.

/// The [`Shot::dir_cluster`] of a capture whose folder is on the native root (no FAT cluster exists).
pub const NATIVE_DIR: u32 = u32::MAX;

/// `None` = the root is not the native volume (the FAT walk answers). `Some(Ok(dir))` = the capture
/// folder `<home>/<leaf>` exists on the volume the mount table puts `/home` on.
fn native_capture_dir(mt: &Actor, plan: &DirPlan) -> Option<Result<String, Refusal>> {
    use crate::fs::vfs::NodeKind;
    if !native_root() {
        return None; // SCREENSHOTFAT (B556): the one native-root question, shared with PRTSCR-ST
    }
    let dir = alloc::format!("{}/{}", plan.home_str(), cur_leaf().0);
    let mut created = 0u32;
    let mut at = String::new();
    for c in dir.split('/').filter(|c| !c.is_empty()) {
        at.push('/');
        at.push_str(c);
        match mt.stat(&at) {
            Ok(st) if matches!(st.kind, NodeKind::Dir) => {}
            Ok(_) => {
                dir_refused(plan, &at, c, "a file is in the way (native)");
                return Some(Err(Refusal::NoSession(WHY_BAD_HOME)));
            }
            Err(_) => {
                if mt.create(&at, NodeKind::Dir).is_err() {
                    dir_refused(plan, &at, c, "native create");
                    return Some(Err(Refusal::NoSession(WHY_BAD_HOME)));
                }
                created += 1;
            }
        }
    }
    let owner = home_owner(plan); let stamped = stamp_owner(mt, &dir, &owner); serial_println!(
        ":: PRTSCR-DIR: theme={} user={} home={} dir={} path={} created={} owner={} dir_owner={} rung=0 volume=unafs reason=session -> RESOLVED ::",
        crate::video::theme::NAME,
        plan.user_str(),
        plan.home_str(),
        dir,
        dir,
        created, owner.as_deref().map(owner_uid).unwrap_or("none"), stamped // SCREENSHOTFAT (B556): HOMEPRIV (B528) — the capture folder carries its home's owner row (written only where absent)
    );
    Some(Ok(dir))
}

/// The file name for a native-root capture, by the same rules as [`choose_name`] / [`shot_name`] /
/// [`named_replace`] — asked of the mount table's directory, never of a FAT cluster.
fn native_pick(mt: &Actor, vol: VolId, dir: &str, named: &Option<(&'static str, String)>, kind: u32) -> Result<(String, &'static str), Refusal> {
    let free = |n: &str| mt.stat(&alloc::format!("{}/{}", dir, n)).is_err();
    if let Some((_, n)) = named {
        let _ = mt.unlink(&alloc::format!("{}/{}", dir, n));
        return if free(n) { Ok((n.clone(), "named")) } else { Err(Refusal::AllTaken(vol)) };
    }
    let ladder = |stem: &str| -> Option<String> { (0..MAX_CAPTURES).map(|i| alloc::format!("{}{}.PNG", stem, i)).find(|n| free(n)) };
    if kind != 0 {
        if let Some(n) = shot_clock_name() {
            if free(&n) {
                return Ok((n, "clock"));
            }
        }
        let from = if shot_clock_name().is_some() { "clock" } else { "clock-unset" };
        return ladder("SHOT").map(|n| (n, from)).ok_or(Refusal::AllTaken(vol));
    }
    let from = match clock_name() {
        Some(n) if free(&n) => return Ok((n, "clock")),
        Some(_) => "clock-taken",
        None => "clock-unset",
    };
    ladder("SCREEN").map(|n| (n, from)).ok_or(Refusal::AllTaken(vol))
}

/// VOLUMES M1 — PRTSCR-ST's read-back for a native-root shot: the size the mount table holds.
#[allow(dead_code)] // reached from PRTSCR-ST, whose caller is feature-gated
fn native_readback(shot: &Shot) -> bool {
    // PRTSCR4 (B493): read back the path the capture REPORTS (the mount table's, the one the toast names) and score
    // that it is in the capture folder the theme names (`<home>/Desktop`) — a shot that lands anywhere else FAILs here.
    let p = if shot.path.is_empty() { alloc::format!("{}/{}", shot.dir, shot.name) } else { shot.path.clone() };
    let in_dir = p.rsplit_once('/').and_then(|(d, _)| d.rsplit('/').next()).map(|leaf| leaf.eq_ignore_ascii_case(DIR_CAPTURE.0)).unwrap_or(false);
    let sized = crate::shell::vfs_mount_table().stat(&p).map(|s| s.size as usize == shot.bytes).unwrap_or(false);
    let ok = sized && in_dir;
    serial_println!(":: PRTSCR-ST: native read-back path={} bytes={} in_capture_dir={} -> {} ::", p, shot.bytes, if in_dir { "yes" } else { "no" }, if ok { "PASS" } else { "FAIL" });
    ok
}

// ======================== PRTSCR4 (rmbp-ledger B493) — THE GLASS SAYS WHERE ========================
//
// Flight 26: "i took a screenshot but apparently screenshot is broken now". The capture lands on the Desktop
// folder (the theme's word, SCRSHOT-DESKTOP), but the desktop draws no files and the whole-panel capture —
// the key Peter pressed — was the one shape that posted nothing, so a landed capture looked like no capture.
// Every USER capture (the key, the chords, region/window, the `screenshot` verb) now ends here: one wire line
// and one toast through THE notice router (DIALOG2: information -> toast). A named state shot (`shot <state>`)
// and `tests prtscr` do not come here — a toast on the glass would land in the next state's golden.

/// PRTSCR4 — `[prtscr] saved path=<p> bytes=<n> -> toast`, and the toast `Screenshot saved` / `~/Desktop/<name>`.
pub fn announce(shot: &Shot) {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let to = {
        // A toast is ONE line under a 24-char title (`postbox::TL`/`LL`; `Screenshot saved to Desktop` is 27), so the title
        // says what and the line says WHERE — the file home-relative (`~/Desktop/Screenshot 2026-10-06 at 14.57.18.png`,
        // 46 of 52); the wire keeps the whole path.
        if crate::video::postbox::post_for(shot.who, b"system", b"Screenshot saved", home_rel(&shot.path).as_bytes(), b"Open", crate::video::postbox::ACT_OPEN_FILE, shot.path.as_bytes()) { "toast" } else { "toast-dropped" } /* NOTIFYCENTER (B622): the post carries an open-file action */ // DIALOG2 (B404): THE router — information -> toast
    };
    #[cfg(not(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    let to = "no-glass";
    serial_println!("[prtscr] saved path={} bytes={} -> {}", shot.path, shot.bytes, to);
}

/// Who asked for the pending capture.
static ASKED_BY: AtomicU32 = AtomicU32::new(0);
fn person() -> u32 {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    return crate::video::postbox::person();
    #[allow(unreachable_code)]
    0
}
/// A capture is open (a fixture waits on it).
#[cfg(feature = "witness")]
pub fn capturing() -> bool {
    SLICING.load(Ordering::Acquire)
}

/// PRTSCR4 — `/home/<u>/rest` -> `~/rest` (the toast's line); any other path as it is.
#[allow(dead_code)] // the toast arm is feature-gated
fn home_rel(p: &str) -> String {
    match p.strip_prefix("/home/").and_then(|r| r.find('/').map(|i| &r[i..])) {
        Some(rest) => alloc::format!("~{}", rest),
        None => String::from(p),
    }
}

// ── SMALLFIX7 (rmbp-ledger B501) — TAIL-APPENDED: `tests prtscr` ─────────────────────────────────────
// Flight 27: `tests prtscr` -> `NOT-FOUND` (no fixture by that name), and the `refused — capture in flight` line
// printed INSIDE `tests quarrylive` — `prtscrdir`'s in-flight arm, fired by a service pass while another fixture
// ran, holding the door shut on purpose. `defer_fast` now runs a body only while its own fixture runs, and this
// fixture is the door test by name: it WAITS (bounded) for any real capture to finish, TAKES the door the way
// `capture` does (compare-exchange), presents a request to `service`, and scores the one counted refusal.
// Registered from the `tests` verb's ensure line (`smallfix7::ensure`), never from the service pass: under
// `tests-at-boot` a registration RUNS, and running this inside `service` would nest `prtscrdir`'s own door arm.

/// Register `tests prtscr` once.
pub fn prtscr_fixture_arm() {
    static ARMED: AtomicBool = AtomicBool::new(false);
    if !ARMED.swap(true, Ordering::AcqRel) {
        crate::tests::register("prtscr", prtscr_selftest);
    }
}

/// `tests prtscr`: wait for the capture door, take it, and read the refusal a request meets while it is held.
pub fn prtscr_selftest() {
    const WAIT_MS: u64 = 10_000;
    let t0 = crate::arch::ms();
    while (IN_FLIGHT.load(Ordering::Acquire) || SLICING.load(Ordering::Acquire)) && crate::arch::ms() < t0 + WAIT_MS {
        crate::arch::sched::yield_now();
    }
    let waited = crate::arch::ms().saturating_sub(t0);
    if SLICING.load(Ordering::Acquire) || IN_FLIGHT.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
        serial_println!(":: PRTSCR: fixture door=held waited_ms={} took=0 -> SKIP reason=capture-in-flight (a real capture held the door past the wait) ::", waited);
        return;
    }
    let (_, _, r0) = census();
    let was_pending = PENDING.swap(true, Ordering::AcqRel);
    let was_said = DEFERRED_SAID.swap(false, Ordering::AcqRel);
    service_owed(); // QUEUESLEEP2 (B557): the fixture drives the body past the one-load door
    let (_, _, r1) = census();
    PENDING.store(was_pending, Ordering::Release);
    DEFERRED_SAID.store(was_said, Ordering::Release);
    IN_FLIGHT.store(false, Ordering::Release);
    let refused = r1.wrapping_sub(r0);
    serial_println!(
        ":: PRTSCR: fixture door=free waited_ms={} took=1 refused={} released=1 -> {} ::",
        waited, refused, if refused == 1 { "PASS" } else { "FAIL" }
    );
}

// PUMPWITNESS (rmbp-ledger B518) — the capture selftest off the usb-pump. FILE TAIL, so no line above moves.
// The pump's storage-ready pass called `selftest_once` inline every pass (a PNG encode + FAT write and
// read-back when it fires); it now calls `selftest_post`, which posts ONE `prtscr-witness` task on
// `smp::worker_cpu(0)` (JOBSCAN's `spawn` shape, fs/jobs.rs) and forgets it. The task re-asks the selftest
// on a 20 ms nap — its own waits (no session, no volume, read-only source) are unchanged — and exits once
// it has latched (`ST_DONE`, hoisted here from the fn so the task can read it) or `tests prtscr` has been
// registered (the deferred build: R80). Every `:: PRTSCR-ST:` line it prints ends in ` on=worker`. No
// worker core: the call stays inline on the pass, as before, and is retried next pass.
#[cfg(feature = "prtscrst")]
static ST_DONE: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "prtscrst")]
static ST_ON_WORKER: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "prtscrst")]
fn st_on() -> &'static str {
    if ST_ON_WORKER.load(Ordering::Relaxed) { " on=worker" } else { "" }
}

/// PUMPWITNESS: the usb-pump's door to `selftest_once` — post once, never run it on the pump.
#[cfg(feature = "prtscrst")]
pub fn selftest_post() {
    #[cfg(target_arch = "x86_64")]
    {
        static POSTED: AtomicBool = AtomicBool::new(false);
        if POSTED.load(Ordering::Relaxed) {
            return;
        }
        if let Some(cpu) = crate::arch::smp::worker_cpu(0) {
            if !POSTED.swap(true, Ordering::AcqRel) {
                crate::arch::sched::spawn("prtscr-witness", selftest_worker, 0, cpu, crate::arch::sched::PRIO_NORMAL);
            }
            return;
        }
    }
    selftest_once();
}

#[cfg(all(feature = "prtscrst", target_arch = "x86_64"))]
fn selftest_worker(_: usize) {
    ST_ON_WORKER.store(true, Ordering::Relaxed);
    while !ST_DONE.load(Ordering::Relaxed) && !crate::tests::defer("prtscr", selftest_once) {
        selftest_once();
        crate::arch::sched::sleep_ms(20);
    }
    ST_ON_WORKER.store(false, Ordering::Relaxed);
}

// SCREENSHOTFAT (rmbp-ledger B556) — RUNG 0, THE SESSION'S OWN HOME. FILE TAIL, so no line above moves.
// Flight 33 (Peter: "where's the screenshot"): the shell verb and Cmd-Shift-3 both printed `REFUSED READ-ONLY
// (source=sdhc … the boot FAT is sacred (R99) …)` — `Job::begin` ran `mount_capture_target` BEFORE it asked
// `native_capture_dir`, so on the UnaFS card the ladder's rung 1 met the read-only boot FAT, rung 2 found no stick,
// and the refusal returned before the native home was ever consulted. The order is now: rung 0 the home on the
// native root (`native_capture_dir`, `volume=unafs`), and the FAT rungs only when the root is not native. A capture
// with no session still refuses first (PRTSCR-HOME), so the ladder never runs for a capture nobody owns.

/// SCREENSHOTFAT — the identity a rung-0 capture reports: the native root has no FAT serial, so `serial=0x00000000`.
const NATIVE_VOL: VolId = VolId { source: "unafs", serial: 0 };

/// SCREENSHOTFAT — is `/` the native (UnaFS) volume? The one question rung 0 and PRTSCR-ST both ask.
fn native_root() -> bool {
    crate::shell::vfs_mount_table().volume_name("/").map(|v| v == "native").unwrap_or(false)
}

/// SCREENSHOTFAT — the FAT a FAT-rung capture mounted. `None` only on rung 0, whose arms never ask; answered with a
/// refusal rather than a panic, per this module's guard-with-a-return discipline.
fn fat(fs: &Option<FatFs>) -> Result<&FatFs, Refusal> {
    fs.as_ref().ok_or(Refusal::NoVolume(FatError::NoDisk))
}

/// SCREENSHOTFAT — [`fat`] for a closure under [`busy_retry`], which speaks `FatError`.
fn fat_op(fs: &Option<FatFs>) -> Result<&FatFs, FatError> {
    fs.as_ref().ok_or(FatError::NoDisk)
}

/// SCREENSHOTFAT / HOMEPRIV (B528) — the `owner` row of the session's home (`user:<name>#<uid>`), read at kernel
/// authority; `None` when the home carries none (a FAT root, or a home that predates HOMEPRIV and has not re-ensured).
fn home_owner(plan: &DirPlan) -> Option<String> {
    use crate::fs::vfs::{AttrValue, KERNEL_PRINCIPAL};
    match crate::shell::vfs_mount_table().get_attr(plan.home_str(), "owner", KERNEL_PRINCIPAL) {
        Ok(AttrValue::Str(s)) => Some(s),
        _ => None,
    }
}

/// SCREENSHOTFAT — the uid an owner value names (`user:<name>#<uid>` -> `<uid>`), for the PRTSCR-DIR line.
fn owner_uid(row: &str) -> &str {
    match row.strip_prefix("user:").and_then(|r| r.rsplit_once('#')) {
        Some((_, uid)) if !uid.is_empty() => uid,
        _ => "none",
    }
}

/// SCREENSHOTFAT / HOMEPRIV — give `path` the home's owner row when it has none, HOMEPRIV's migration shape
/// (`MountTable::set_attr` at kernel authority, never over an existing row). The kernel made the folder and the file
/// at `KERNEL_PRINCIPAL`, and `NativeBackend::create` writes no row for a kernel creator, so without this a capture
/// in a private home would be readable by every principal that knows its path. Returns the verdict token:
/// `set`, `kept` (a row is there), `none` (the home has no owner to copy), `unread`, `failed`.
///
/// QUARRYPRINCIPAL C6 (SR10298): only for the kernel's own captures (the serial wire's `screenshot`): a file or folder a
/// person's handle creates on the native volume is born with their row (`none` here).
fn stamp_owner(mt: &Actor, path: &str, owner: &Option<String>) -> &'static str {
    use crate::fs::vfs::{AttrValue, VfsError};
    if !mt.is_kernel() {
        return "none";
    }
    let Some(want) = owner else { return "none" };
    match mt.get_attr(path, "owner") {
        Err(VfsError::Backend("no-attr")) => {}
        Ok(_) => return "kept",
        Err(_) => return "unread",
    }
    match mt.set_attr(path, "owner", AttrValue::Str(want.clone())) {
        Ok(()) => "set",
        Err(_) => "failed",
    }
}

// QUEUESLEEP2 (rmbp-ledger B557) — the pump's idle cost of `service`, ONE relaxed load. FILE TAIL, so no line above moves.
// Flight 33's `pump_what_worst=prtscr` was a real Cmd-Shift-3 inside the window (the PRTSCR-VOL ladder and its refusal lines,
// 23 ms, under the bound), but the idle path the promise named was not one load either: `dir_fixture` ran `defer_fast`
// (an Acquire load of `tests::RUNNING`, a `CUR.try_lock` spin while any `tests` verb runs, and an AcqRel SWAP of its latch
// on EVERY pass), then `DONE`, `PENDING` and `SLICING`. `OWED` folds all of it into one word: set at boot (the first pass
// registers the fixture), set by `request`/`request_rect` AFTER `PENDING`, and cleared only by `settle` on the idle return,
// which clears first and re-checks `PENDING`/`SLICING` second (SeqCst both sides of the race), so a press that lands between
// the idle check and the clear re-opens the door instead of being stranded.
static OWED: AtomicBool = AtomicBool::new(true);

/// QUEUESLEEP2 — a request is armed: the next `service` pass takes the body. `Release` orders the `PENDING` store before it.
#[inline]
fn owe() {
    OWED.store(true, Ordering::Release);
}

/// QUEUESLEEP2 — the idle return: close the one-load door, then re-open it if a request or a slice raced the close.
fn settle() {
    OWED.store(false, Ordering::SeqCst);
    if PENDING.load(Ordering::SeqCst) || SLICING.load(Ordering::SeqCst) {
        OWED.store(true, Ordering::SeqCst);
    }
}

// PRTSCROFFPUMP (rmbp-ledger B1024) — the capture's encode + save leave the hid pump. FILE TAIL, so no line above moves.
// Flight 38 boot 1 (f38-boot1.log on hw-rmbp, cited): a Cmd-Shift-3 capture ran its ~600 sliced units (PRTSCR-ASYNC,
// ~31 ms each) for 19 s ON THE USB PUMP, every deep UnaFS write and stamp frame on the pump's own stack; the pump
// overflowed its 16 KiB in unit (5) right after `:: SHOTZIP: … -> PASS ::` (`high=17712 holding=2`) and PUMPWEDGE then
// read the dead pump. The pump's job is HID. `service()` (its :526 line, same-line fold) now POSTS the open capture:
// ONE `prtscr-capture` task (PUMPWITNESS's `selftest_post` shape: spawn once, exit when done) on SMALLFIX8's off-pump
// core rule (`fs::bootlog::off_pump`: `xhci_worker_cpu(0)`, never the pump's core — a FAT rung takes the xHCI storage
// loan) at PUMPSTACK's measured `PUMP_PATH_STACK_SIZE`, driving the SAME `service_owed` body: `Job`, `JOB`'s
// twice-per-slice lock, `OWED`/`settle`, the InFlight deferral and every PRTSCR/SHOTZIP/SHOTMOUNT line unchanged. No
// frame is copied (the rows are read from the panel unit by unit, as before). No such core, or not x86: `false`, and
// the pump drives the slices inline as before (said once per boot).

/// PRTSCROFFPUMP — a `prtscr-capture` task is driving the capture (set by the post's swap, cleared by the task's exit).
#[cfg(target_arch = "x86_64")]
static CAP_POSTED: AtomicBool = AtomicBool::new(false);
/// PRTSCROFFPUMP — the inline fallback has been said (once per boot).
#[cfg(target_arch = "x86_64")]
static CAP_INLINE_SAID: AtomicBool = AtomicBool::new(false);

/// PRTSCROFFPUMP — the pump's door: `true` = a worker drives (or now will drive) the capture, the caller returns.
#[cfg(target_arch = "x86_64")]
fn capture_post() -> bool {
    if CAP_POSTED.load(Ordering::Acquire) {
        return true;
    }
    let pump = crate::hidstall::pump_cpu();
    let Some(cpu) = crate::arch::smp::xhci_worker_cpu(0).filter(|&c| c != pump) else {
        if (PENDING.load(Ordering::Relaxed) || SLICING.load(Ordering::Relaxed)) && !CAP_INLINE_SAID.swap(true, Ordering::Relaxed) {
            serial_println!("[prtscr] capture inline on=pump (no worker core apart from the pump's c{}: the slices stay on the pump as before)", pump);
        }
        return false;
    };
    if CAP_POSTED.swap(true, Ordering::AcqRel) {
        return true;
    }
    if PENDING.load(Ordering::Relaxed) || SLICING.load(Ordering::Relaxed) {
        serial_println!(
            "[prtscr] capture owed on=pump cpu={} -> to=prtscr-capture cpu={} stack={} (PRTSCROFFPUMP: the encode + save leave the hid pump)",
            pump, cpu, crate::arch::sched::STORE_STACK_SIZE
        );
    }
    crate::arch::sched::spawn_stack("prtscr-capture", capture_worker, cpu, cpu, crate::arch::sched::PRIO_NORMAL, crate::arch::sched::STORE_STACK_SIZE); // X86STACKPAPER (SR10335): 32,104 B by direct calls
    true
}

/// PRTSCROFFPUMP — other arches: the pump drives the slices inline, as before.
#[cfg(not(target_arch = "x86_64"))]
#[inline]
fn capture_post() -> bool {
    false
}

/// PRTSCROFFPUMP — `prtscr-capture`: drive `service_owed` until `OWED` settles, then exit. The exit closes its race
/// as `settle` closes `OWED`'s: clear `CAP_POSTED`, re-check `OWED`, and take the work back only by winning the swap,
/// so a request that lands after the drain is driven by this task or re-posted by the pump, never stranded.
#[cfg(target_arch = "x86_64")]
fn capture_worker(cpu: usize) {
    let t0 = crate::arch::ms();
    let (c0, r0) = (CAPTURES.load(Ordering::Relaxed), REFUSALS.load(Ordering::Relaxed));
    let mut passes: u32 = 0;
    loop {
        while OWED.load(Ordering::Acquire) {
            service_owed();
            passes = passes.wrapping_add(1);
            if IN_FLIGHT.load(Ordering::Relaxed) && !SLICING.load(Ordering::Relaxed) {
                crate::arch::sched::sleep_ms(20); // the door is held by a verb's synchronous capture: wait it out, do not spin
            } else {
                crate::arch::sched::yield_now();
            }
        }
        CAP_POSTED.store(false, Ordering::SeqCst);
        if OWED.load(Ordering::SeqCst) && !CAP_POSTED.swap(true, Ordering::SeqCst) {
            continue;
        }
        break;
    }
    let (c1, r1) = (CAPTURES.load(Ordering::Relaxed), REFUSALS.load(Ordering::Relaxed));
    if c1 != c0 || r1 != r0 {
        serial_println!(
            "[prtscr] encode+save on=prtscr-capture cpu={} passes={} wall_ms={} captures={} refused={} -> done",
            cpu,
            passes,
            crate::arch::ms().saturating_sub(t0),
            c1.wrapping_sub(c0),
            r1.wrapping_sub(r0)
        );
    }
}

/// `tests glassauth`: open a capture as the key does, run it until its file exists and holds bytes, and leave it parked
/// for a logout to end. `(the file, made through the mount table)`.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn glasswit_park() -> Result<(String, bool), String> {
    let t0 = crate::arch::ms();
    while IN_FLIGHT.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
        if crate::arch::ms().saturating_sub(t0) > 10_000 {
            return Err(String::from("a capture is in flight"));
        }
        crate::arch::sched::yield_now();
    }
    let shut = |why: String| {
        END.free();
        IN_FLIGHT.store(false, Ordering::Release);
        Err(why)
    };
    set_rect(0, 0, 0, 0, 0); // the whole panel, whatever region a fixture asked for last
    let mut job = match begin_as(Actor::person(), person()) {
        Ok(j) => j,
        Err(e) => return shut(e.sentence()),
    };
    loop {
        match job.slice() {
            Ok(None) => {}
            Ok(Some(_)) => return shut(String::from("the capture finished first")),
            Err(e) => return shut(e.sentence()),
        }
        if let Phase::Stream(st) = &job.phase {
            if st.created && st.done > 0 {
                break;
            }
        }
    }
    let r = (job.vpath.clone(), job.routed);
    SLICING.store(true, Ordering::Release);
    *JOB.lock() = Some(job);
    Ok(r)
}
