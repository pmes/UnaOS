MEASURE: PASS

# BLKBUSY DESIGN-R2 — measure R2

Measured: `/home/pmes/src/github.com/pmes/exec/scratch/blockbusy/DESIGN-R2.md` (239 lines) against
`/home/pmes/src/github.com/pmes/exec/blockbusy` @ 7012d3d8b, read-only. The base branch's one-line compile fix is not in that
tree and nothing below depends on it. Paths are under `unaos/crates/kernel/src/` unless written in full. **[code]** = read at
this sha, **[guess]** = reasoned, not read.

PASS, with the numbered CONDITIONS at the end. All four R1 blockers are closed in substance. Round 2's new parts need four
corrections, none of which reopens the design:
- the scope budget undercounts (it adds the time slept, not the time spent waiting);
- the reap backstop must not print;
- prefs' `sleep_ms(50)` never returns on QEMU raspi4b;
- a partial free cut by the deadline must be said.

---------------------------------------------------------------------------------------------------------------------------

## 1. R1 blockers

| R1 | Status | Where in R2 |
|---|---|---|
| B1 kill while parked | **Closed**, with condition 2 (no print in the reap) | §2: the probe before every sleep (`busy_park`), plus two backstop calls in `reap_killed` |
| B2 per-claim bound | **Closed in shape, wrong in arithmetic** (condition 1) | §1: a per-scope budget in the slot. It counts only the time slept, not the `masked_loan_wait` spins |
| B3 64-cluster limit | **Closed** (see §4 below) | §3: 16384 clusters; the zero-publish fallback is cut; the fixture file is 40 KiB, so the raise is exercised |
| B4 census | **Closed** | §5/§6: `PARK_REFUSED_REAL` / `_FORCED`; aarch64 prints `skip (no park)`; legs other than A are x86-only; RAII restores |

R1 conditions C2, C3 (NoPark kept, `holds_any` cut, `sync.rs` untouched), C4, C5 (x86-only `put_file` swap-first, RemFat
residual R3b), C7, C8, C9, C10 and C11, and all five cuts, are taken as R1 meant them. Two exceptions:
- C7(e): read the clock in `GETINFO_TICK_HZ` units (condition 6).
- C8: the arch-neutral `sleep_ms(50)` (condition 5).

---------------------------------------------------------------------------------------------------------------------------

## 2. (a) The two calls in x86 `reap_killed`

### Context [code]
`reap_killed` (`arch/x86_64/sched.rs:6586-6636`) has two callers. Both run on the scheduler stack with IF=0:
- `run()`'s READY arm (`:6507-6517`). The task Box has been popped; no run-queue lock is held there.
- `park_blocked`'s `PARK_SLEEP` arm (`:6785-6799`), after `drop(sleepers)`.

Its own doc says no scheduler, wait-queue or heap lock is held, and it already frees the address-space slot and drops the Box
(heap). Atomics and heap work are legal there.

### What each call does [code]
- `fs::fat::replace::release_dead(tid)` (`fs/fat/replace.rs:242-254`) is atomics over the 10 slots, plus one `serial_println!`
  per released slot.
- `park_release_dead` is new. Specified as a CAS `tid -> 0` over the 16 slots, it is atomics only.
- Order between the two and `drain_release_dead`: they touch disjoint objects, so it is irrelevant.

### Printing from `reap_killed` [code], with a [guess] on the last link
`serial_println!` -> `serial_line::emit` (`serial_line.rs:100-140`):
- It formats into a stack buffer.
- `fold_take` uses `try_lock`.
- `LINE_BUSY` spins a bounded `MASKED_SPINS`.
- Then `forward` -> `arch::serial::_print` (`arch/x86_64/serial.rs:60-`), which reaches `SERIAL1`, `fbcon::_print` and
  `drivers::xhci::ftdi::mirror`. The FTDI console path is the one that held the xHCI loan in the NETHANG history
  (`arch/x86_64/mod.rs:76-83`).

I found no existing `serial_println!` on the scheduler stack inside `reap_killed`; the `[pump] dead` print at `:9199` is in
`singleton_dead_check`, a task context. Whether `_print`'s sinks are safe on the scheduler stack is **[guess]**. A print buys
nothing there, so condition 2: the backstop is silent. `release_dead` gains a quiet form (or a `say: bool`) that returns the
count. The count goes into `PARK_KILLED_RELEASED`, and the next `[blkbusy]` line or the census says it.

### Can a backstop release a LIVE task's lock? [code] No
- Task ids come from one monotonic `NEXT_TID: AtomicU64` (`arch/x86_64/sched.rs:1900`; `fetch_add` at `:2437`, `:2730`,
  `:2985`), so no id is ever reused.
- `VOL_OWNER` is either a task id or `cpu | 1<<63` (`fs/fat/replace.rs:152-157`), never equal to a task id.
- `release_dead` matches `VOL_LOCK && VOL_OWNER == tid`. While `VOL_LOCK` is true no other owner can CAS the slot. The dead
  task's own `VolGuard::drop` never runs, because its frames are abandoned.
- If the task instead unwound through the probe (the normal path), its guard already released the slot, and the backstop finds
  nothing. A double release is impossible.
- The same reasoning holds for the park slot, keyed by tid with a CAS.

---------------------------------------------------------------------------------------------------------------------------

## 3. (b) aarch64 `retire_killed` needs no backstop — the reading holds [code]

aarch64 kill boundaries are `yield_now` (`arch/aarch64/sched.rs:4474`), `timer_preempt` (`:5228`, `:5302`), the SVC entry
(`arch/aarch64/syscall.rs:6867`, before the body) and the off-CPU `retire_killed` at dispatch (`:5410-5418`).

Kill requests come only from `sched::kill(pid, asid)` in the EL0 process verbs (`arch/aarch64/syscall.rs:8183`, `:8498`).
`kill_slot_for` matches that tid or that ASID (`arch/aarch64/sched.rs:4725-4735`), so a kernel task, which has no ASID and no
pid row, is not a kill target.

A `VolGuard` on aarch64 can be held in an EL0 syscall body in two places: `selfdiag::path_fulfil` (the selfdiag
`SYS_PATH_*`), and the EL0 FAT verbs, which per `fs/fat/replace.rs:350-355` take NAMESPACE, not the volume lock. In both
the body is IRQ-masked; nothing there yields or sleeps (the masked `vol_lock` spins, `crate::hlt` is a masked WFI, claims
refuse at once); and `timer_preempt` cannot fire while masked. So no aarch64 kill boundary is reachable while a `VolGuard` is
held.

Caveat: this reading covers the FAT paths only. Every other aarch64 EL0 syscall that unmasks (`sys_sleep_ms`, futex,
`yield`) was confirmed to hold no FAT lock only by the absence of a FAT call in its body: **[guess]** for the bodies not
opened. The existing stated aarch64 leak (a dead kernel holder, `fs/fat/replace.rs:122`) is unchanged.

---------------------------------------------------------------------------------------------------------------------------

## 4. (c) The limit at 16384 clusters [code]

### Heap
- `replace_whole`'s length check calls `chain_clusters` (`fs/vfs.rs:4271`): one `Vec<u32>`, 64 KiB at the cap, dropped at once.
- The post-publish free calls `FatFs::free_chain`, which walks `chain_clusters` again (`fs/fat.rs:4015-4021`): another 64 KiB,
  held during the free.
- Peak is about 64 KiB per swap at a time, transient, in a syscall or kernel task. Acceptable.

### Hold
- Under `VolGuard`, the swap does two things that scale with the old file: walks the old chain twice (the check, then the
  free's walk) and frees it one `set_fat_entry` RMW per cluster, each inside `with_fat_lock_src` (FAT sector read, then the
  write(s)).
- Today's `truncate(0)` pays the same walk and the same per-cluster free under the same `VolGuard` (`fs/vfs.rs:1514-1517`).
  The designer's claim, no hold longer than today's truncate of the same file, holds.
- The absolute figure is large. 16384 RMWs at roughly 1-3 BOT transfers each is tens of seconds on the QEMU stick
  **[guess: per-transfer time]**. A ring-3 TRUNC runs its body with IF=0 (SFMASK), and the block holder's BOT pump waits with
  `crate::hlt()`, which is a masked `pause` (`arch/x86_64/mod.rs:84-91`). So that CPU takes no timer tick for the whole free.
- This is pre-existing for truncate. The raise does not create it, but it routes more saves into it on purpose. FREECHAINBATCH
  (128 FAT32 entries per sector: 16384 clusters = 128 sector RMWs) is what makes the raise cheap, so it must be queued as the
  next storage row, not "someday" (condition 9).

### Waiters during an 8 MiB free
| Waiter | What happens |
|---|---|
| Masked non-scope (kernel masked contexts) | Spin 4 x budget (8 s), then `None`, "busy", nothing written (`fs/fat/replace.rs:207-237`); R4. |
| Scope waiters (ring-3 path syscalls) | Park until their scope budget (6 s), then "busy" -> -EAGAIN; the runtime retries 2 s, then the caller is told. |
| Unmasked kernel waiters | `hlt` for 8 s, then busy. prefs `save_domain` / `put_file_atomic` answer `Err`; the save is lost for that attempt and said on serial. |

All of them end clean with nothing written. None of them deadlocks.

### `Replaced` with leaked clusters
- [code] After the publish, `FatSwapVol::free_chain` (`fs/fat/replace.rs:589-620`) runs `fs.free_chain(first)`.
- If a `set_fat_entry` meets Busy and `busy_park` answers false (scope spent), the walk stops. The clusters before that point
  are free; the rest stay allocated and named by nothing.
- The core reports `Freed::Leaked`, and `replace_whole` answers `Replaced { leaked: true }` (`fs/vfs.rs:4298-4310`).
- `path_write_as` returns `data.len()`: right for the caller, whose bytes are in.
- The leak is permanent disk space until a checker runs (the tree has none that reclaims lost clusters, by grep for a
  lost-cluster sweep: **[guess]**), up to 8 MiB per event.
- Condition 3: a leaked swap is said, rate-capped, and counted in the census as `leaked=`.

---------------------------------------------------------------------------------------------------------------------------

## 5. (d) The scope deadline, and a writer that hits it mid-run holding `VolGuard`

### The budget undercounts (condition 1) [code]
`busy_park` adds "the time slept" to the scope (DESIGN-R2 §1). But each pass of the claim loop first runs
`masked_loan_wait`, which spins IF=0 up to `LOAN_MASKED_WAIT_MS` = 10 ms on a published holder (`drivers/block.rs:4297`,
`:4349-4387`), and only then sleeps one tick (about 1 ms).

Against a holder that keeps republishing (a kernel worker reading back-to-back, `fs/fat.rs:886-914`), a pass costs about
11 ms but counts 1 ms. The 6 s "bound" is then about 66 s of wall time, mostly spent IF=0. The same holds for the RMW and
`vol_lock` sites if they spin before parking.

Fix: the slot stores a wall-clock deadline (`now + LOAN_PARK_BOUND`) set at the scope's first refusal. Every park site
compares `now` against it.

### What happens at the deadline mid-run [code]
- **Data run, first chunk refused:** `write_sectors` -> `Busy` -> `write_grow` returns `Busy` -> -EAGAIN. Clusters already
  linked to the tail stay linked; a retry re-walks and reuses them (`fs/fat.rs:3304-3326`).
- **Later chunk refused:** `Io` -> -EIO, and an in-place run is torn (R1, stated).
- **FAT RMW inside `claim_run`:** the wrapper stops with `Busy`; the claim is compare-and-claim, so nothing is half-written.
- **The size publish (`publish_dirent_if`, a DIR RMW) refused:**
  - an append leaves its data in linked clusters past the published size; a retry rewrites them (idempotent);
  - an in-place overwrite has already changed the bytes, so the caller hears -EAGAIN for a write whose bytes landed; a retry
    rewrites the same bytes (idempotent).
- **In every case** every later park site in the scope answers `Busy` at once, so the body unwinds and `VolGuard` drops. The
  deadline therefore bounds the hold that parking adds. It does not bound plain device time, which is the §4 hold.

---------------------------------------------------------------------------------------------------------------------------

## 6. (e) How leg X kills a parked writer [code]

`sched::spawn_stack_killable(name, entry, arg, cpu, prio, stack, Arc<KillSwitch>)` (`arch/x86_64/sched.rs:7866-7881`; used
by `shelltask.rs:156`, `:540`, `video/wm.rs:33144`) gives a KERNEL task a `KillSwitch`. `task_kill_armed` reads it
(`:2850`). `KillSwitch::request()` (`:256-265`) arms the kill and calls `kill_wake_parked`, which moves a sleeping armed task
to READY (`:6705-6731`).

No ring-3 helper is needed:
1. The contender is spawned killable, masks interrupts, opens a `ParkScope`, and calls `path_write_as(TRUNC)` on
   `/BLKBUSY.TXT` while the holder keeps the loan.
2. The fixture waits for `PARK_WAITS` to move (the contender is asleep holding `VolGuard`), then calls `kill.request()`.
3. The contender is evicted, resumes in `busy_park`, the probe sees the kill, answers `Busy`, and its frames unwind
   (`VolGuard` and the slot drop).
4. Being a kernel task, it is reaped at its next yield or sleep park.
5. PASS = `kill.is_reaped()` within a bound, then `vol_lock("blkbusy-x", Default)` succeeds at once from the fixture task, then
   no park slot names the contender's tid.

Go-red 3 (backstop removed, probe skipped once by a witness hook):
1. The contender's evicted resume skips the probe and calls `sleep_ticks` again.
2. The `PARK_SLEEP` arm reaps it holding `VolGuard`.
3. Without the backstop, `vol_lock` then waits its 8 s and fails: X is red.

This works as designed. The hook must be one-shot and witness-only (condition 7).

---------------------------------------------------------------------------------------------------------------------------

## 7. (f) The `vein_ring3` retry bound on raspi4b [code]

- `SYS_GETINFO` (`unaos/crates/una-abi/src/lib.rs:161-163`, `:530-540`) returns `ticks` in a per-arch unit,
  `GETINFO_TICK_HZ` (D1 note `:38-48`). The 2 s bound must be computed through that constant, never as "ms".
- On QEMU raspi4b, `percpu.ticks` is frozen and `SYS_SLEEP_MS` is a `yield_now` (`arch/aarch64/syscall.rs:7510-7526`;
  `arch/aarch64/sched.rs:5148-5155`). The clock never advances there, so the 100-iteration backstop is the only bound: about
  100 yields, milliseconds of real time. The retry is then nearly nothing on that board, which the design accepts and states.
- The lanes are x86 and aarch64 virt, where ticks advance. On a real Pi the ticks are live.
- Acceptable as written, with the unit fix (condition 6).

`SYS_WRITE` retry on aarch64 [code]: every `EAGAIN` return in the EL0 FAT write path returns before
`FILE_OFFSET[..].store` (`arch/aarch64/syscall.rs:7365-7412`), so a retried `SYS_WRITE` rewrites the same bytes at the same
offset. It is idempotent: no double write, no skip. This settles DESIGN-R2 §9's open question for the paths read.

---------------------------------------------------------------------------------------------------------------------------

## 8. Other findings in R2's new text

### prefs `sched::sleep_ms(50)` (§4) [code]
On aarch64, `sleep_ticks` never wakes where the timer is not live, i.e. QEMU raspi4b (`arch/aarch64/sched.rs:5148-5155`). A
prefs `load` running in a task there would park forever and settings would never load. Condition 5: use the
`sys_sleep_ms` shape (`timer::is_live()` ? `sleep_ticks` : `yield_now`), or a bounded busy wait on `arch::ms()`.

On x86 from a non-task context, `sleep_ticks` is a no-op (`arch/x86_64/sched.rs:3757-3760` returns at once when `current` is
null), so the re-read is immediate. That is harmless; state it.

### lumen's `hist_fail` words, the C11 wording, and RING3SAVEBUSY
Fine. No guarded file is touched by R2's list: `player.rs`, `keymap.rs`, `una-abi`, `xhci/mod.rs`, quartzite, bandy,
`video/text.rs` and `audio_core` are all absent. `sync.rs` is untouched.

---------------------------------------------------------------------------------------------------------------------------

## CONDITIONS (build from these)

1. **Wall-clock scope budget.** Each `ParkScope` slot stores `deadline_ms`, set to `arch::ms() + LOAN_PARK_BOUND_ms` at the
   scope's FIRST refusal. Every park site — the `claim_xhci_for_io` masked loop, `with_fat_lock_src` / `with_dir_lock_src`
   between attempts, and the `vol_lock` masked wait — answers `Busy` / `None` once `arch::ms() >= deadline_ms`. The
   `masked_loan_wait` spins count because the clock is wall time. Do not keep a "time slept" counter.

2. **Silent reap backstop.** In x86 `reap_killed`, before `drop(task)` (`arch/x86_64/sched.rs:6631`), add these two calls:
   - `crate::fs::fat::replace::release_dead_quiet(task.id) -> u32`: the body of today's `release_dead` without its
     `serial_println!`. `release_dead` keeps its print and calls the quiet form.
   - `crate::drivers::block::park_release_dead(task.id)`: CAS `tid -> 0` over the 16 slots.

   Neither prints. The counts add to `PARK_KILLED_RELEASED`, said in the next `[blkbusy]` line and in the census. Both match by
   exact tid; ids come from the monotonic `NEXT_TID` (`:1900`), so a live task's lock is never released.

3. **Say a leaked swap.** When `replace` answers `Replaced` or `Kept` with `leaked: true`, the TRUNC and `put_file` callers
   print `[blkbusy] swap leaked path=<p> (old chain partly freed; lost clusters)`, rate-capped like the refuse line, and count
   it. The census adds `leaked=<n>`. It is not a FAIL condition.

4. **Probe.** Add `pub fn sched::current_kill_armed() -> bool`, a wrapper over `current_kill_requested`
   (`arch/x86_64/sched.rs:6643-6653`). `busy_park` calls it immediately before each `sleep_ticks(1)` and answers false when
   armed. No park site sleeps except through `busy_park`.

5. **prefs re-read sleep.** The one re-read in `load` waits through a helper that never hangs: on aarch64,
   `if timer::is_live() { sleep_ms(50) } else { yield_now() }` (the `sys_sleep_ms` shape, `arch/aarch64/syscall.rs:7517-7522`);
   on x86, `sched::sleep_ms(50)` (a no-op outside a task, which is fine). The rest of C8 is as DESIGN-R2 §4.

6. **Runtime clock.** `vein_ring3` measures the 2 s retry as `ticks * 1000 / una_abi::GETINFO_TICK_HZ` from `SYS_GETINFO`,
   with the 100-iteration backstop. It retries -EAGAIN on `path_read`, on each PATH write, on `SYS_READ` and on `SYS_WRITE`.
   The `SYS_WRITE` retry is safe: an aarch64 EAGAIN never advances `FILE_OFFSET`. State the raspi4b early expiry in the ledger
   row.

7. **Leg X** as in §6 of this report:
   - the contender is spawned with `spawn_stack_killable`;
   - the kill is `KillSwitch::request()` after `PARK_WAITS` moves;
   - PASS = `is_reaped()`, then `vol_lock` succeeds at once, then no slot names the tid;
   - go-red 3 uses a one-shot, witness-only "skip the probe once" hook plus removal of the backstop calls.

8. **Fixture file and limit.** `/BLKBUSY.TXT` = 40 KiB (over 64 clusters at spc=1). `FAT_REPLACE_MAX_OLD_CLUSTERS = 16384`.
   Leg W must assert that the answer came from the swap (a `PARK_*`- or swap-side counter moved), not from the truncate
   fallback.

9. **Queue.** FREECHAINBATCH goes in QUEUE.md as the next storage row, with this text: "a TRUNC or swap over an 8 MiB FAT32
   file at spc=1 frees 16384 clusters one RMW each under `VolGuard`, IF=0 in a ring-3 syscall." This is pre-existing for
   truncate; the raise routes more saves into it.

10. Everything else as DESIGN-R2 states: §0-§8, the R1 conditions it took, the five cuts, and the file list plus `release_dead_quiet`
   in `fs/fat/replace.rs`.

## NOT CHECKED
- Whether `_print`'s sinks (`SERIAL1`, fbcon, the FTDI mirror) are safe on the scheduler stack (made moot by condition 2).
- The bodies of aarch64 EL0 syscalls that unmask, beyond the absence of FAT calls.
- Whether any lost-cluster reclaimer exists.
- Real per-RMW timing on the QEMU stick.
- The prefs `load` caller's context on each arch.
- The save-error UIs of aether, holocron, midden and diag.
- The Orin `sdmmc_tegra` path.
- The base branch's compile fix.
