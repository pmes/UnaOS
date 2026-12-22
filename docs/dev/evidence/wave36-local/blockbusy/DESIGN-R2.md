# BLKBUSY (LEDGER SR10274) — design round 2: a busy storage device is waited for, never reported as -EIO

Read-only; `exec/blockbusy` @ 7012d3d8b; paths under `unaos/crates/kernel/src/`. **[code]** read, **[guess]** not read.
Answers MEASURE-R1 (B1-B4, C2-C11) and the seat's rulings; replaces DESIGN.md.
Sheets: `docs/dev/blueprint/cores.md` (BP-cores-23), `storage.md` (BP-storage-8, -11). The executor adds one storage row:
"a storage claimant parks only inside a ParkScope, with the preempt-off count 0 and no NoPark guard; one scope parks at most
LOAN_PARK_BOUND in total" (anchors: `ParkScope`, `busy_park`).

## 0. Decision
1. **x86 ring-3 path syscalls park.** Each opens a `ParkScope`. When a claim made with interrupts masked is refused, the
   caller sleeps one tick and re-runs `masked_loan_wait`, then tries again. The same rule applies between FAT RMW retries and
   while waiting on the FAT volume lock. **The total parked time per scope is at most `LOAN_PARK_BOUND` = 3 x `hw_wait_budget()`
   (about 6 s)**. Past that, every park site in the scope answers `Busy` at once.
2. **Kill.** Before every sleep, every park site checks for a kill. A backstop in x86 `reap_killed` gives back the FAT volume
   lock and the park slot.
3. **-EAGAIN, not -EIO.** Busy reaches ring 3 as -EAGAIN. The runtime (`vein_ring3` `files.rs`) retries it on a clock bound and
   never reports a short read as success.
4. **TRUNC and `put_file` use the swap.** `PATH_W_TRUNC` over an existing file goes through the existing chain swap
   `MountTable::replace`, which keeps the old file on any Busy. Kernel `put_file` tries the swap first (x86 only). The
   old-chain limit is raised so real files take the swap (§3).
5. **aarch64 gets C9 only.** That is: the Busy fold removed, busy mapped to EAGAIN, C7, prefs (C8), and the 3x unmasked bound.
   No parking (PARK-ARM is queued).
6. **Cut:** the fairness turn, `reg::holds_any` (`sync.rs` untouched), the in-place zero publish, the `fat_reason` word.
   No guarded file changes.

## 1. Where a caller waits (x86)
**Legal to sleep [code].** A syscall may `switch_context` (`arch/x86_64/syscall.rs:2546-2549`). `sleep_ticks` snapshots IF and
resumes the syscall still masked (`arch/x86_64/sched.rs:3756-3778`; the `sys_sleep_ms` note at `syscall.rs:3025-3037`). The
wake is timer-driven, so no wake-up can be lost (`sched.rs:3746-3777`).

**Forbidden [code]:** sleeping with the preempt-off count held (reset by the next task, `sched.rs:9493-9522`; FAT and dir RMWs
hold it, `fs/fat.rs:1101-1111`, `:1144-1153`), and inside `with_unafs` (mask + `MOUNT`, `fs/unafs.rs:567`, `:895`).

**Park test, at each refusal:** a `ParkScope` open for the current task; `!preemptoff::witness().0` with a current task
(`sched.rs:9605-9617`); no `NoPark` held (only `with_unafs_arm`, `fs/unafs.rs:895`, takes one).

Placement is the guard. MEASURE-R1 §1 read every parking path and found no lock other than the FAT volume slot (`VolGuard`)
held at a parking claim. Order is slot first, then block loan (`fs/fat/replace.rs:123`). No loan holder calls into `fs/`, so
there is no AB-BA cycle.

**Scopes (x86 only)** open at the top of `sys_pathread` (`syscall.rs:30706`), `sys_pathwrite` (`:30968`), `sys_spawn_path`
(`:30768`) and `sys_pathio` (`selfdiag`, `:30050`).

Never opened by kernel tasks, by x86 `SYS_OPEN`/`SYS_READ`, by the KATs (`drivers/block.rs:4414`, `:4451`, `:4853`) or by PTP
`claim_only` (`:4493`). All of these get today's answers.

**The scope table.** It has 16 task-id-keyed slots, the `LoanPtpMark` shape (`drivers/block.rs:5085-5109`). Each slot holds
`(tid, deadline_parked_ms_left)`.
- A 17th caller gets today's behaviour. It is counted in `PARK_DECLINED_SCOPE` and said once:
  `[blkbusy] park scope table full (16): today's refusal`.
- A slot is released by RAII drop and by the reap backstop (§2).

**One park step, `block::busy_park(site) -> bool`:** false if the task's kill is armed or the scope's parked time has reached
the bound; else `sleep_ticks(1)`, add the time slept to the scope, true.

Call sites:
- **`claim_xhci_for_io`, masked branch (`drivers/block.rs:74-76`).**
  `loop { match masked_loan_wait() { Ok/NotReady -> return; Busy -> if !eligible || !busy_park("claim") { count; return Busy } } }`.
  Each pass re-runs `masked_loan_wait` (C2), so its ≤ 10 ms spin on a running holder catches the gap between a holder's
  chunks. `masked_loan_wait` re-reads `this_cpu()` itself (`:4350`), and after each sleep nothing else caches the CPU.
- **`with_fat_lock_src` / `with_dir_lock_src` (`fs/fat.rs:1330`, `:1355`), between attempts, outside the lock.**
  - If `busy_park` returns true, the attempt does not count toward `RMW_BUSY_ATTEMPTS`, and the time cap is the scope's.
  - If it returns false and the caller is not eligible, keep today's `hlt`, its 64-attempt cap and its 2 s cap.
  - If it returns false and the caller is eligible, stop with `Busy`.
- **`vol_lock`'s masked wait (`fs/fat/replace.rs:231-235`).** Same rule; it stops with `None` ("busy"). Today's 4x-budget cap
  is kept for callers that are not eligible.

**Unmasked bound (both arches),** `claim_xhci_for_io`'s hlt loop (`drivers/block.rs:78-89`): 3 x `hw_wait_budget()` at
preempt-off count 0; 1x, as today, when held.

**The turn is cut.** Build it (row STARVETURN) only if leg R's `waited_ms` > 1000 with its 300 ms holder, or
`PARK_REFUSED_REAL > 0` in any unforced run.

## 2. Kill while parked (B1)
**Today [code]:** the `PARK_SLEEP` arm reaps a killed sleeper (`sched.rs:6785-6799`); `reap_killed` (`:6586-6636`) releases no
lock (the `replace::release_dead` chain, `lockowner.rs:121`, runs only on Fault/OOM, `sched.rs:8861`). A parker killed holding
`VolGuard` would leave the volume locked until reboot.

**Fix part 1: probe before every sleep.** Add `pub fn sched::current_kill_armed() -> bool`, a pub wrapper of
`current_kill_requested` (`sched.rs:6643-6653`; IF=0 at every park site). `busy_park` calls it before every `sleep_ticks`.
When it is armed, the park site answers `Busy`; frames unwind and guards drop; the task retires at the syscall-return kill
boundary.

**Fix part 2: backstop in `reap_killed`.** It covers the window between the probe and the switch. Two plain calls go before
`drop(task)` (`sched.rs:6631`), next to `drain_release_dead`:
```
crate::fs::fat::replace::release_dead(task.id);   // BLKBUSY (SR10274): a FAT volume slot held by a reaped parker
crate::drivers::block::park_release_dead(task.id); // BLKBUSY (SR10274): its park-scope slot
```
Both exist: the memory-budget branch adds its own plain call here (the login key run's reap release); the three calls
release different objects, order-independent, and merge as adjacent lines. Legal: `reap_killed` runs IF=0 with no scheduler,
wait-queue or heap lock (its doc); `replace::release_dead` is atomics plus one `serial_println` (safe there: **[guess]**; else a
counter). Contract as the Fault path: unpublished clusters leak, an in-place run may be torn, a swap cut after publish leaks
only; the reaped frames' heap leaks (accepted).

**aarch64 needs no backstop in this change [code]:** `retire_killed` (`arch/aarch64/sched.rs:4992`) takes READY tasks
off-CPU and `kill_check_current` (`:4968`) exits at a boundary; an EL0 syscall body runs IRQ-masked (`arch/aarch64/syscall.rs:12`),
its `vol_lock` wait spins masked without yielding (`fs/fat/replace.rs:231`), and nothing parks there: an EL0 task cannot reach a
kill boundary holding a `VolGuard`. A killed unmasked kernel task holding one is the existing stated leak (`fs/fat/replace.rs:122`;
`lockowner::release_dead` is a no-op there, `lockowner.rs:122-135`); kills key on EL0 slots (`:4975`) **[guess: kernel tasks are
not kill targets]**. Not included.

## 3. Busy to the top, and the write forms
| Site | Change |
|---|---|
| `fs/fat.rs:909` `read_sectors` | `Err(BlockError::Busy)` → `FatError::Busy`, anywhere in the run. |
| `fs/fat.rs:958` `write_sectors` | `Busy` → `FatError::Busy` only when the first chunk was refused (`off == 0`). After that it stays `Io`, because `fatswap_core` requires that a Busy call mutated nothing (`unaos/libs/fs/fatswap_core/src/lib.rs:72-74`). The `fx` hook is unchanged. |
| `fs/attrsys.rs:31` `errno_of` | `Backend("busy")` → `una_abi::EAGAIN`. `fat_err` already says "busy" (`fs/vfs.rs:1226`). |

**The old-chain limit (B3).**
- Today `FAT_REPLACE_MAX_OLD_CLUSTERS = 64` (`fs/vfs.rs:4196`, checked only at `:4272`). On the QEMU stick (spc=1) that is
  32 KiB.
- New value: **16384 clusters**. That is 8 MiB at spc=1, 64 MiB at spc=8, and 64 KiB of `u32` heap for `chain_clusters`.
- **What bounds the hold.** The swap holds `VolGuard` from its locate until the old chain is freed. The free costs one
  `set_fat_entry` RMW per cluster (`fs/fat.rs:4015-4021`). That is exactly the cost today's `truncate(0)` pays under the same
  `VolGuard` (`fs/vfs.rs:1515-1517`), so the raise makes no hold longer than today's truncate of the same file.
- **Waiters still give up cleanly.** A waiter on the volume lock gives up at its own bound (4 x budget for kernel callers, the
  scope deadline for parking ones) with nothing written.
- **The parking writer's own scope deadline.** It can cut the post-publish free. The answer is then `Replaced` with
  `leaked = true`, and only the remaining old clusters leak (`fs/vfs.rs:4298-4310`).
- Larger files answer `Kept(Unsupported)` and fall back to today's truncate (residual R3a).
- QUEUE row FREECHAINBATCH: free a chain per FAT sector, not per cluster.

| Write form | After |
|---|---|
| `PATH_W_TRUNC` over an existing file (`syscall.rs:30934-30944`) | Calls `mt.replace(path, data, who, ReplaceOpts{})`. **`Replaced`** → `data.len()` and the write loop is skipped. **`Kept(Unsupported)`** or **`Kept(NoSuchPath)`** → today's truncate + write (trash.rs:498 is the precedent). **Any other `Kept(e)`** → `errno_of(e)`; the old file is intact. **`Unsure`** → -EIO and one line `[pathwrite] replace unsure path=<p> why=<w>`. Missing file or a directory: as today. |
| Two TRUNC behaviour changes (both accepted; in the SR10274 row) | (a) A file with the read-only or system attribute (`fs/vfs.rs:4277-4279`) and the flight recorder's log (`:4264-4268`) are now refused (-EIO); today's truncate rewrote them. (b) The entry keeps its attribute and creation stamp, and its mtime is restamped by `slot_put` (`fs/fat/replace.rs:84-93`); today's delete + create made a fresh entry. |
| Chunked save: TRUNC, then 32 KiB chunks | Chunk 1 is the swap (it always fits: `PATH_IO_MAX` = `FAT_REPLACE_MAX_BYTES`). Chunks 2.. are data runs that park. Residual R1. |
| In-place overwrite (`write_grow`, size published last, `fs/fat.rs:3350-3352`) | Data runs park. Mid-run it stays `Io`. Residual R1. |
| Kernel `put_file` (`fs/vfs.rs:4026-4035`) | **x86 only in this change** (`cfg(target_arch = "x86_64")`). For an existing file with `data.len() <= FAT_REPLACE_MAX_BYTES`, it calls `self.replace` first, inside its own re-entrant `fat_hold`, using the TRUNC answer table above. Otherwise today's unlink + create + write. On aarch64 the swap would re-key EL0 owner rows (C5.c), so aarch64 keeps today's path. |
| `put_file_atomic` / prefs `save_domain` | Unchanged; already safe (`<p>.new` is adopted, `prefs.rs:304-316`). |
| Sticks under `/volumes` (`RemFat` does not forward `replace`, `fs/removable.rs:604`) | Unchanged: delete-then-create. Residual **R3b**, QUEUE row **REMFATREPLACE** (next arc): "a save to a USB stick must not be able to lose the old file". |

## 4. Ring 3 and kernel readers
**Runtime, `unaos/libs/sys/vein_ring3/src/files.rs` (C7):** (a) `read` `Files::Path` (`:122-136`) and (b) `Files::Open`
(`:137-158`): a negative after some bytes returns the errno, never a short count; (c) `size` (`:163-176`): an errno at `off > 0`
returns it; (d) `exists` (`:236-240`): only `ENOENT`/`ENOTDIR` answer false, so a final -EAGAIN is not "absent" (lumen's
numbering, `user-lumen/src/main.rs:1204`); (e) `path_read`, each PATH write in `append`, each `SYS_READ`/`SYS_WRITE` retry
-EAGAIN with `SYS_SLEEP_MS(20)`, bounded by 2 s of `SYS_GETINFO` ticks with a 100-iteration backstop (on QEMU raspi4b ticks are
frozen and the sleep is a yield, `arch/aarch64/syscall.rs:7510-7526`: the cap expires early there, accepted); (f) a retried TRUNC
mutated nothing (`Kept(busy)`); a retried later chunk reuses linked clusters (`fs/fat.rs:3304-3326`).

**Residual R1 must reach the person.** The one saver that goes through `vein_ring3` is `user-lumen` (grep of `files::append`:
`user-lumen/src/main.rs:1350`, `:1405`, `:1420`, `:1475`). Every failed append reaches `hist_fail` (`:1207-1217`). It already
says, in the window: `history: <op> failed (<code>); this conversation is not being saved`. That is the sentence. The change
adds the words for -11: `vein_ring3::files::why(code) -> &'static [u8]` (`-11` → `the disk stayed busy`, `-5` →
`the disk reported an error`, others → empty), put after the code by `hist_fail`. So the person reads, for example,
`history: append failed (-11, the disk stayed busy); this conversation is not being saved`.

The hand-spelled savers and readers do not use `vein_ring3`: `user-aether/src/store.rs:76`, `user-holocron/src/main.rs:257-273`,
`user-midden/src/fsio.rs:144`, `user-una/src/fs.rs:208-225` (its Ctrl+S shows `write <errno>`, `:421-425`), and
`user-diag/src/main.rs:150`, `:584-620`. They get **one QUEUE row, RING3SAVEBUSY**, naming all five: retry -EAGAIN and say the
save failed in a sentence.

**C11 wording.** `user-una/src/fs.rs:92` and `user-midden/src/main.rs:245` become
`EAGAIN (the loader refused: process table or memory's limit, or the disk stayed busy)`.

**prefs (C8), `prefs.rs`:**
- `read_all_strict(p) -> Result<Option<Vec<u8>>, ()>`: `NoSuchPath`, `machine_refused` (B1156, `:184`) and oversize →
  `Ok(None)` (absent); any other `stat`/`read` error → `Err(())`.
- `read_all` becomes `read_all_strict(p).ok().flatten()` for its 28 callers.
- `read_domain` (`:304-316`): a refused read of the domain or its `.new` → `Err(())`.
- `load` (`:320-360`):
  - A domain refused for a READ (not a parse) is re-read once after `sched::sleep_ms(50)` (the kernel task may sleep). If it
    is still refused, it joins `held_v`.
  - `domains_listed() -> Result<Vec<String>, ()>` replaces `domains_on_volume()` in `load`. A refused listing sets `HELD`,
    holds every save, says `[prefs] settings/ listing refused: saves held`, and skips the legacy migration and its `save()`
    (`:335-346`, `:364-366`).

**Fonts** (`video/text.rs`, guarded, unchanged): fixed from below by the 3x unmasked bound. That the desktop service pass runs
unmasked is a **[guess]**. Wallpaper and settingsfiles are display-only; no change.

## 5. Observability
- The once-per-boot line `[xhci] loan masked claim -> Busy ... first refusal, once` stays verbatim (`drivers/block.rs:4724-4733`).
- New line, at most one per 1000 ms, with a suppressed count:
  `[blkbusy] refuse who=<tid> site=<claim|rmw|vol> waited_ms=<n> why=<bound|kill|inelig> suppressed=<k>`.
- First park of the boot, once: `[blkbusy] park first who=<tid> waited_ms=<n>`.
- `loan_shed_contend`'s latch save and restore (`:4877-4889`) also saves and restores this line's rate-cap stamp.
- Counters: `PARK_WAITS`, `PARK_MAX_MS`, `PARK_REFUSED_REAL` (eligible caller past the bound, outside forced legs),
  `PARK_REFUSED_FORCED` (forced legs only), `PARK_KILLED`, `PARK_DECLINED_SCOPE`.
- `block::busy_census()` prints `:: BLKBUSY: waits=<n> max_ms=<m> refused=<REAL> forced=<F> killed=<k> -> PASS|FAIL ::`, with
  FAIL iff REAL > 0. On aarch64 it prints `:: BLKBUSY: -> skip (no park) ::`.

## 6. Tests
Witness builds, `crate::tests::defer("blkbusy", ..)` (boot path, not `selftest.rs`'s frozen roster). `sys_pathread`'s body
becomes `pub(crate) fn path_read_as(..) -> Result<Vec<u8>, i64>` (no behaviour change); the contender runs masked, count 0, scope
open. Legs other than A are `cfg(target_arch = "x86_64")`. RAII guards restore the bound override and `fx` state on every exit.
File `/BLKBUSY.TXT`: 40 KiB of old bytes (over 64 clusters at spc=1: the raised limit is exercised).

| Leg | Holder (CPU a) | Contender (CPU b) | PASS |
|---|---|---|---|
| R | Takes the loan, sheds it (the Z71 KAT shape, `drivers/block.rs:4821-4889`), holds 300 ms. | `path_read_as` | Old bytes, no errno, `PARK_WAITS` +1, waited ≥ 250 ms. |
| W | Same. | `path_write_as(TRUNC, 4 KiB)`, then read back. | ok=4096, new bytes. |
| K (forced) | Same; the bound is forced to 50 ms (counted FORCED). | TRUNC write. | -EAGAIN; file reads the old bytes. |
| P (forced) | None; `replace::fx` Busy on the slot's sector (`fs/fat.rs:819`). | TRUNC write. | -EAGAIN; old bytes. |
| X kill | Holds 2 s. | `path_write_as` parks while holding `VolGuard`. The fixture arms its kill (fixture task with a `KillSwitch`). | Contender retired, then `vol_lock("blkbusy-x", Default)` succeeds at once, and the park slot is free. |
| A (aarch64) | Held loan. | Masked `FatBackend::read`. | `errno_of` = -EAGAIN, never -EIO; prefs `read_all_strict` = `Err` → held; census line `skip (no park)`. |

**Go-red mutations** (each run once; the named leg must FAIL):
1. Instant refusal restored (`busy_park` returns false): R and W go red.
2. The Busy→Io fold restored at `fs/fat.rs:909` and `:958`: K reads -EIO, and A goes red.
3. The reap backstop removed, and leg X re-run with its kill armed between the probe and the switch. To do that, a fixture
   hook skips the probe once. The volume stays locked, and X goes red.

**Lanes:** x86 `./arroyo test` once; aarch64 `./arroyo test-arm` once; `./arroyo check` both arches.

## 7. Files
Change: `drivers/block.rs` (park, scopes, `busy_park`, `park_release_dead`, census, line); `fs/fat.rs` (`:909`, `:958`,
wrappers); `fs/fat/replace.rs` (`vol_lock` wait); `fs/vfs.rs` (limit `:4196`, x86 `put_file` swap-first); `fs/attrsys.rs`;
`arch/x86_64/syscall.rs` (scopes, `path_read_as`, TRUNC swap); `arch/x86_64/sched.rs` (`current_kill_armed`, two reap calls);
`fs/unafs.rs` (`NoPark`); `prefs.rs`; `unaos/libs/sys/vein_ring3/src/files.rs`; `unaos/crates/user-lumen/src/main.rs`
(`hist_fail`); `unaos/crates/user-una/src/fs.rs:92`, `unaos/crates/user-midden/src/main.rs:245` (words); the fixture's home
(`tests.rs` or a new `fs/blkbusy.rs`, `CHARTER: Matrix — fs-core`).
- Docs: `docs/dev/blueprint/storage.md` (row), `docs/dev/LEDGER.md` (SR10274, with the two TRUNC behaviour changes), and
  `docs/dev/QUEUE.md`: REMFATREPLACE, RING3SAVEBUSY, FREECHAINBATCH, PARK-ARM, STARVETURN (conditional),
  TRUNCINPLACE (kernel truncate callers: `install/abimage.rs:90`, `:242`, `arch/x86_64/linuxabi/sys3.rs:224-231`,
  `fs/bootlog.rs:151`, `fs/rootacl.rs:224`).

Follow each file's own LINE-NEUTRAL or tail-append rule.

**Untouched (guarded):** `video/player.rs`, `keymap.rs`, `una-abi`, `drivers/xhci/mod.rs`, quartzite, bandy, `video/text.rs`,
`audio_core`. None is needed. `sync.rs` is also untouched.

## 8. Residuals
- **R1.** A save larger than 32 KiB refused at chunk k > 1 after the scope bound, or an in-place overwrite refused mid-run,
  leaves the file torn. The person is told in a sentence by lumen (§4); the five hand-spelled savers are covered by
  RING3SAVEBUSY.
- **R2.** aarch64 never parks (PARK-ARM). The finding's "same shape, worse there" stands, eased by C7's restart.
- **R3a.** An old FAT file over 16384 clusters, or a `put_file` of more than 32 KiB, keeps delete-then-create.
  **R3b.** `RemFat` sticks keep delete-then-create (REMFATREPLACE).
- **R4.** Masked non-scope waiters on a FAT volume slot spin up to 8 s on the sleeper's CPU (`fs/fat/replace.rs:231`). This is
  bounded, and they answer busy.
- **R5.** A killed parker reaped in the probe-to-switch window leaks its heap frames and any unpublished clusters.

## 9. Not determined by reading
Whether `serial_println` is safe from `reap_killed`'s context; how a fixture arms a `KillSwitch` on a kernel task (leg X may need
a ring-3 helper); whether QEMU timing starves a parker without the turn (leg R answers it); that aarch64 kernel tasks are never
kill targets; the desktop font pass's mask state; the save-error UIs of aether, holocron, midden, diag; whether a refused aarch64
EL0 `sys_write` mutated nothing before -EAGAIN; the Orin `sdmmc_tegra` path.
