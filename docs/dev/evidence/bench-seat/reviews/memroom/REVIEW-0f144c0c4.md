# MEMROOM re-review — exec-platform 4b8110515..0f144c0c4 (read-only, by sha)

REVIEW: FAIL

The fixes for B1 and B2 are sound where they reach. Conditions 2-10 are met. One new blocker comes from B2's own
generation scheme: every ELF-window program's image is now uncharged, and its end floods the serial with drift lines.
One B2-class leak remains on the new A3 path.

## Blockers

### N1. Both loaders bind the image grant BEFORE the slot reset, so the grant is stale at once
- x86: `map_elf_model` binds the grant at elf.rs:467. The next step, `memory::xwin_free(slot)` (elf.rs:469), calls
  `usermem::slot_end` (memory.rs:4354).
- aarch64: `place` binds the grant at xwin.rs:~688. The next step, `slot_placed` (:698), runs
  `slot_free` -> `slot_end` (xwin.rs:186-187).
- `slot_end` swaps the bound `PEND` back into `TOT_P` and bumps `SGEN[s]`. The later
  `settle(g, pages + tables)` therefore sees a stale grant and does nothing (usermem.rs `unpend` returns false).
- Result: the image, stack and window tables of every ELF-window program (aarch64: every program; x86: every
  ELF-window model program) are never in HELD or TOT_H. The per-slot cap and the global term cannot see them, so this
  is uncharged memory.
- At the program's end, `xwin_free`/`slot_free` release every page. Once the slot's HELD (its heap pages only) is used
  up, each further page release clamps and calls `say_drift`. That prints one `[mem] drift at=release` line per page,
  hundreds per program end.
- The x86 run cannot show this: the x86 fixtures are flat images, and the final logs have 0 drift lines. No Pi run was
  made at this tip. The memroom fixtures on aarch64 go through `place()` and will print the lines.
- Fix: bind after the reset. On x86, put `g.bind(slot)` after `xwin_free(slot)`. On aarch64, bind after
  `slot_placed`; the `fail` before it then cancels instead of settling.
- Test: add `um::drift() == drift0` to the PASS condition of `tests memroom`. That would have caught this.

### N2. A3's whole-file charge is slotless, so a reaped launcher leaks it (B2 on a new path)
- `usermem::image_copy_charge` asks with `SLOT_NONE`. The grant is held across the whole-file read, which is
  preemptible and is file I/O, in `spawn_path_checked` (x86 syscall.rs:~30855, aarch64 :~26587).
- SLOT_NONE grants are not in `PEND`, so `slot_end` does not return them. Kill the caller while it is preempted in the
  read and `TOT_P[Heap] += st.size` stays forever. One leak can be up to `user_image_cap()`, and it can be repeated.
- Fix: charge `caller_slot()`, as list, query and staging now do.

## Conditions
1. Close the two windows in which the KDF holder word disagrees with the lock (keyring.rs `held_run`, `RunGuard::drop`):
   - `KDF_HOLDER` is stored after `try_lock` succeeds;
   - it is zeroed in `RunGuard::drop` before the inner guard unlocks.

   A task reaped inside either window (an x86 timer preemption) leaves the lock held with `KDF_HOLDER == 0`. Nothing
   then releases it, and every kernel KDF waits 60 s and is skipped for the rest of the boot. Run lock + store, and
   zero + unlock, with interrupts off (`without_interrupts`), or fold the holder into the lock word.
2. The 60 s bound gives the person a false sentence. `kdf_grow` returns false when `kdf_take_wait` gives up, and
   `ring_login` then stores `DOOR_REFUSED`. The notice says "not enough memory in one piece and this computer could
   not set that aside", but the cause was a busy run. `kdf()`'s EBUSY gives only `door none reason=kdf-refused` and
   the person sees nothing. Give the busy case its own words, for example "Your keyring is busy; it stays locked. Lock
   and unlock to try again."
3. Rate-limit `say_drift` to one line per burst or per slot end, with the count. As written, one release prints one
   line, so a drift at teardown prints once per page.
4. Class B: no `try_zeroed` failure says anything. Each site returns -ENOMEM to ring 3 with no `[mem]` line and no
   card. No site leaves a half-built object: every buffer is reserved before any copy, read or effect.
   `bus_reply_enqueue` (both arches) is the exception in effect: the verb (e.g. `bus_cp`) has already run when the
   reply frame fails, so the requester gets no reply, not a sentence. Add one rate-limited `[mem] REFUSED what=bus`
   line. Reserve the reply frame before the verb runs, or state it as accepted.
5. In `mark()`, the path taken when all 32 marks are in use replaces a mark with a plain store, racing the CAS clears
   in `syscall_entry`/`marks_clear_slot`. `MARK_N` can drift. This costs only speed: it never misattributes and never
   loses a refusal. Use a CAS there too.
6. Key material. A reaped holder's run is wiped at the next take (`KDF_WIPE`), and only then. Until that take, Argon2
   state sits in kernel-only RAM that is never mapped; acceptable. The dead task's kernel stack (the copied password
   `inb`, the key `out`) is freed without being wiped. That predates this change; record it on the ledger.
7. Run `tests memroom` on the Pi at the fixed tip: aarch64 has not run since 3c1312fc6. Also add an x86 leg that
   launches an ELF-window model fixture, so `map_elf_model`'s charge is exercised.

## The questions asked

**B1: each path by which a holder can die.**
- `kdf_task_gone` is called at:
  - x86 `exit()` (sched.rs:3697): reached by normal exit, `terminate` (fault and oom) and the stackguard exit;
  - x86 `reap_killed` (sched.rs:6586): a kill reaped while preempted or yielded, the READY arm and the PARK_SLEEP arm;
  - aarch64 `exit()` (sched.rs:5050): exit, and an EL0 fault -> `sched::exit`;
  - aarch64 `retire_killed` (sched.rs:4993).
- It releases a run only when `KDF_HOLDER == tid + 1`. That value is set only while that task holds the guard, and
  `kdf_task_gone` is called only for a task that is ending. A LIVE holder is never released: two live tasks never share
  an id.
- The holder finishing at the same moment is safe in the order shown: RunGuard's drop zeroes the word first, so the
  CAS fails. Residual windows: condition 1.
- Leg (k) on x86 (a kernel task holding the run, its guard forgotten, killed spinning) shows `run_free=true`.

**The 60 s bound.** The serial line is `[holocron] kdf run busy past 60000 ms at=<..> — the keyring step is skipped`.
The login or unlock press waits up to 60 s on the worker. The person then sees either the false memory sentence
(through `kdf_grow`) or nothing (through `kdf`): condition 2. Logout is no longer unbounded.

**B2: grants of a reaped task.**
- Exactly once for slot grants: `ask` and `bind` add to `PEND` and record `SGEN` under BUDGET. `slot_end` swaps `PEND`
  to 0, takes it out of `TOT_P` and bumps `SGEN`. A later settle or cancel of that grant is ignored.
- `SGEN` is a u64 that only increments, so it never wraps in practice.
- A slot reused by a new tenant between a grant and its stale return: the stale grant is ignored and the new tenant's
  books start at 0. Correct.
- Holes: SLOT_NONE grants held across preemption (N2), and the binding order that makes healthy grants stale (N1).
- Linux-shim grants are SLOT_NONE but are committed or cancelled with no preemption point that matters between.

**Conditions 2-10 of the previous review.**
- 2: met. The run is kept at logout, and a missing run is taken again.
- 3: met in code. The notice is posted after the desktop is built, or at once at unlock. It has not been seen on glass:
  `cards=0`, and there is no `[login] keyring words posted=` line in the evidence.
- 4: met.
- 5: met (BP-ring3-20 states the value is advisory, with condition 11's sentence).
- 6: met. Pool frames ask the frames global term and are released on free.
- 7: met as written, but see N1 and condition 3.
- 8: met.
- 9: met (per-task marks, and BURST is opened after the Pacer/Query return); see condition 5.
- 10: met (one load when no task is marked).

**A3, head then charge.** No harmful window. The head check only decides whether to charge. The charge is `st.size`
from the earlier `open_read`. The full read is capped at `st.size` and checked again: the length, then
magic/class/endianness/machine on the full copy. The loader then validates the ELF itself. If the file changes
between the reads, the result is a refusal or a short read, never an overrun or an uncharged copy larger than the
charge.

**SINKDRAIN, SERWIRE, U2.** This change does not cause them, as far as I can tell from reading the code.
- S5DRAIN, SINKDRAIN and SERWIRE print at serial lines 1060-1088, before `tests memroom` runs (line 1550). Nothing
  this change adds runs earlier except `kdf_arm`, the class-B `try_zeroed`s and the one-load `syscall_entry`; none of
  them prints or blocks.
- The same code passed all three in `serial-x86-final.log` and `serial-x86-gored3.log`.
- U2 (HELLO.BIN, a 72-byte flat image) takes the fixed loader: no grant, only `slot_begin`/`slot_end`. Its
  `SYS_EXIT` -> `on_exit` returns None when no burst is open. `syscall_entry` does one load or a bounded 32-entry
  scan. No ask can refuse it at start.
- U2 also failed the same way in `serial-x86-gored.log` (14:17), which is 4b8110515 code from before 3c1312fc6.
- Leg (k)'s spinning kernel task is reaped (`reaped=true`) before U2 runs.

**For the FAT-lock design touching x86 `reap_killed`.** `kdf_task_gone` is a same-line fold at the head of
`fn reap_killed(task: Box<Task>) {`, x86 sched.rs:6586. It runs before the `done_sem` post and the address-space
release. Put the FAT release on its own line after it, or as a second fold on that line. Either order is safe:
`kdf_task_gone` takes no lock and does no I/O. The aarch64 counterpart is folded into `let tid = task.id;` at
aarch64 sched.rs:4993.

**Guarded files.** una-abi has no change in 4b8110515..0f144c0c4: the tail block is still exactly the 14 lines of
condition 9. player.rs, keymap.rs, xhci/mod.rs, quartzite, bandy, video/text.rs and audio_core are not touched.

## Not checked
- Whether `video::notify` draws a notice posted from `desktopbuild::service`.
- The ring-3 callers' wording when a class-B site returns -ENOMEM.
- PTP and exFAT listing bounds.
- Whether aarch64's `retire_killed` runs for a task killed while it is inside EL1 without yielding (the commit says
  "at its next dispatch").
