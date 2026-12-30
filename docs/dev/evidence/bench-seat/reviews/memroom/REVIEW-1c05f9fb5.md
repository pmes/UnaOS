# MEMROOM third pass — exec-platform 0f144c0c4..1c05f9fb5 (code tip 4eb5f0b29), read-only, by sha

REVIEW: PASS WITH CONDITIONS

N1, N2 and my earlier conditions 1-5 are closed. Nothing I read is a blocker: no leak, no uncharged program memory,
no stuck login, no unzeroed page, no false sentence to the person.

Two things are still open:
- **R8's request gate cannot do its job.** Its worst-case figure is about a tenth of what one request can allocate.
  When it fails, the person still gets a true sentence.
- **The new kernel listing paths have run nowhere.** Leg g2 was skipped on both lanes.

## Conditions
1. **REQ_WORST is an underestimate on every request that reads the store.**
   - REQ_WORST = 6 × FRAME_MAX ≈ 24.6 KiB (BODY_MAX 4096 + header).
   - Holocron's `read_all` (user-holocron main.rs:233-254) allocates a `PATH_IO_MAX` (32 KiB) buffer before anything
     else, so that buffer alone is over the bound.
   - It then grows `out` up to `FILE_CAP` (64 KiB). On the power-of-two size-class heap the growth reallocates through
     the classes and copies, and the 64 KiB grow briefly holds 64 KiB and 128 KiB blocks together.
   - One get, list or unlock-time read can therefore peak at about 220 KiB, against a gate of about 25 KiB.
   - `spare()` is also only an upper bound: a free block serves only its own class.
   - Result: the gate passes requests that then fail allocation. Holocron then panics with EXIT_OOM and the backstop
     restarts it with the ring locked. The person is told ("Keyring restarted / It ran out of memory. Unlock it
     again…"), so the sentence is true, but the no-memory answer R8 intended almost never fires.
   - Fix: set REQ_WORST from the handlers. At least
     `PATH_IO_MAX + FILE_CAP.next_power_of_two() * 2 + 3 * FRAME_MAX`, or measure the peak on the host with a
     counting allocator. Also reserve `read_all`'s `out` once at `FILE_CAP`, so it never doubles through the classes.
2. **The Holocron backstop can loop.** `holocron_backstop` (keyring.rs ~:420) allows one restart per 30 s, with no
   overall limit. A Holocron that runs out of memory again on every start (condition 1 makes that likely under
   pressure) restarts every 30 s for the rest of the session, with a new "Keyring restarted" card each time.
   - Cap it: for example, at most 2 restarts per session.
   - Then post one sentence saying it stays stopped, e.g. "Your keyring stopped: not enough memory. Close other apps,
     then lock and unlock."
3. **`HOLO_SLOT` comes from `usermem::last_begun()`, not from the launch** (keyring.rs:401). A launch that begins
   between Holocron's `slot_begin` and that read records the wrong slot. The effects:
   - another program's out-of-memory end would mark Holocron "restart pending";
   - the backstop then waits for `holocron_verbs_live() == 0`, which happens when Holocron ends for any reason,
     including logout;
   - after logout `session()` is None, so nothing starts, but a real Holocron OOM end would then go unnoticed.

   Fix: take the usermem slot from what `holocron_spawn` returns, or from a slot the spawn path passes through.
4. **The shell's A3 charge ends before its copy does.** `shell::read_el0_image` holds `_copy` only until it returns
   `bytes` (shell.rs ~:6565-6600). The image copy then lives uncharged across the caller's spawn and map. It is a
   kernel task (SLOT_NONE) and is bounded by the image cap, so this is a window, not a leak. Fix: return the `Held`
   with the bytes.
   - Quarry's `launch` (quarry/live.rs ~:1498-1520) keeps `_copy` across its own spawn, so it is charged throughout.
5. **D1's kernel listing overrides have not run.** `FatBackend::list_window`, `NativeBackend::list_window` and
   `UnaFS::ls_visit` inside the kernel ran on neither lane: g2 printed `leg=vol path=/ -> SKIP reason=no-root-listing`
   on x86 and on the Pi.
   - Every ring-3 `PATH_R_LIST` now goes through them: on FAT through `visit_dir`, and on UnaFS through `ls_visit`,
     which Holocron's SecretList uses.
   - Only `ls_visit`'s host test (unafs/tests/ls_visit.rs) exercises any of them.
   - By reading, both match the paths they replace (see D1 below), so this does not block the code.
   - It does block calling D1 done. Before landing, run g2 against a mounted FAT directory and a UnaFS directory. List
     one directory through `list_window_as` in windows. Compare the result byte for byte with the old
     `listing_window(list_as(...))` body at several offsets: 0, a piece edge, and the last byte.
6. **Rate-limit clock.** `say_drift` and `try_zeroed_for` limit by `crate::arch::ticks()` against 1000, with fields
   named `_MS`. The interval is one second only if ticks run at 1 kHz. Use `crate::arch::ms()`.
7. **(Minor)** `SizeClassHeap::try_grow` drops the old bump tail `[top, end)` when the new region is not contiguous
   with it, as `take` already does. Note it once in the heap's doc. It is small, and only at start.

## The questions asked
- **N1 closed on both arches.** The grant is now bound after the reset:
  - x86: `g.bind(slot)` after `xwin_free` + `slot_begin` (elf.rs:473);
  - aarch64: `g.bind(s)` after `slot_placed` (xwin.rs:703). The `slot_placed` failure path now cancels the grant and
    tears the slot down.

  These are the only two `Grant::bind` calls in the kernel. Evidence: x86 `leg=elf ... held_kb=76 drift=0`, Pi the
  same; go-red `held_kb=0 drift=19`.
- **N2 closed.** `image_copy_charge` now charges `caller_slot()`, so a ring-3 launcher reaped mid-read has the charge
  returned by `slot_end`. `caller_slot()` is cfg-correct for aarch64 without EL0 (4eb5f0b29).
- **Condition 1 (KDF holder word).** `try_take` and `RunGuard::drop` set and clear the holder word together with the
  lock, with interrupts off. Neither x86 (preemption) nor aarch64 (yield) can reap a task between the two.
  `kdf_task_gone` is unchanged and still releases only `tid + 1`.
- **Condition 2 (busy words).**
  - `DOOR_BUSY` is set on both the `kdf_grow` timeout and `kdf()`'s EBUSY.
  - The screen says "Your keyring is busy; it stays locked. Lock and unlock to try again."
  - The notice says "It waited a minute and the keyring was still busy…". Both are true.
  - The memory sentence is now said only when memory was the cause.
- **Condition 3.** Drift lines: at most one per interval, carrying the count of unsaid events (but see condition 6).
- **Condition 4.** Every class-B failure prints a rate-limited `[mem] REFUSED what=<site> reason=heap` line.
  - Both bus dispatchers reserve the header-only reply frame before the verb runs. They are
    `sys_msend_for` (aarch64 :23103) and `busx_msend_for` (x86 :25022); the reservation comes after `route_request`.
  - A verb with an effect (cp, write, rm, mv) replies with status and an empty body, so its reply uses the reserved
    frame and cannot fail for memory after the effect.
  - ls and cat have no effect, so their body-sized frames can still fail safely.
  - Ring 3 sees -ENOMEM and nothing on glass; how each program words that was not read.
- **Condition 5.** The mark replacement is now a CAS, and `MARK_N` is adjusted only when the slot was empty.
- **D1, `ls_visit` carry.**
  - An entry exactly at a piece edge: decoding the tail returns `Truncated` while `at < size`. The loop breaks,
    `buf.drain(..p)` keeps the partial entry, and the next piece is appended, so the entry is decoded whole once.
  - An entry longer than a piece: `Truncated` repeats and pieces are appended until it decodes. The carry is bounded
    by `MAX_RECORD_BYTES` (the decode's `LimitExceeded` beyond it) plus one piece, and is reserved fallibly.
  - A truncated blob end gives `CorruptVolume` or a codec error, never a loop.
  - The count's `inode.size - 8` is reached only once 8 bytes are buffered, so it cannot underflow.
  - No name is skipped or repeated within one call:
    - the whole visit runs under one `with_unafs_read` hold, so the directory cannot change between pieces;
    - the window is reset by `w.clear()` if the hold retries its closure;
    - "." , ".." and System entries are filtered exactly as `read_dir_kinds` filters them.
  - Across two `PATH_R_LIST` windows, offset paging can skip or repeat a name if the directory changes in between.
    That was already true of the old whole-list body and is not a regression.
- **D1, `FatFs::visit_dir`.**
  - It uses the same `walk_dir_sectors` and the same per-slot classifier (`classify_dir_slot_lfn`) as
    `scan_dir_sector`, with one `LfnBuf` carried across sectors. First cluster 0 maps to the FAT16 fixed root (None)
    or the FAT32 `root_cluster`, as `read_root` does.
  - The "." / ".." filter is the same (`ListWindow::push`).
  - Locks: `read_dir` takes none ("read-only", fat.rs:2620), and `visit_dir` takes none, so the two match. The visit
    closure only formats bytes into the window; it never re-enters FAT.
  - One allocation is still sized by the directory: `collect_chain`'s cluster list (4 B per cluster).
- **R8 backstop.**
  - It restarts only after the old Holocron's verbs are gone (`holocron_verbs_live() == 0`), so it never restarts
    while that Holocron could still answer.
  - A request in flight to the Holocron that died is lost. The person is told by the "Keyring restarted… Unlock it
    again" card, and a restart leaves the ring LOCKED.
  - With no session, `after_login` returns before starting anything.
  - It can loop (condition 2), and it can attach to the wrong slot (condition 3).
- **D2/D4.** `do_list_cap` and `do_get_cap` check the bound with `value_wire_len` before copying, reserve `out` once
  and fallibly, and return -ERANGE before any byte is written. Correct. `list_attrs` still builds the rows, bounded by
  the codec's 4 MiB record, as the design accepted.
- **SERWIT-1B.** By reading, this change does not cause it. It prints at serial line 936 of `serial-x86-p3.log`,
  long before `tests memroom` (line 1507).
  - Nothing this change adds before that point prints or blocks: `kdf_arm` prints once at boot, there are no drift or
    `REFUSED` lines before 1507, the class-B reservations succeed, and `syscall_entry` is one load.
  - `freed=0 spins=3` is the serial staging ring's drain timing, the same family as the S5DRAIN, SINKDRAIN and SERWIRE
    flakes seen on earlier tips with and without these commits.
- **Guarded files.** una-abi has no change in 0f144c0c4..1c05f9fb5; its tail block is still exactly the 14 lines.
  player.rs, keymap.rs, xhci/mod.rs, quartzite, bandy, video/text.rs and audio_core are untouched.

## Not checked
- How each ring-3 program words a class-B -ENOMEM.
- Whether the "Keyring restarted" notice is drawn.
- `holocron_spawn`'s return values (for condition 3's fix).
- The Pi run with lumen (the Pi leg d printed `kdf=-`).
- exFAT and PTP backends: they still use the charged default body.
