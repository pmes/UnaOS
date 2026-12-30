MEASURE: FAIL

# BLKBUSY DESIGN — measure R1

Measured: `/home/pmes/src/github.com/pmes/exec/scratch/blockbusy/DESIGN.md` (208 lines) against worktree
`/home/pmes/src/github.com/pmes/exec/blockbusy` @ 7012d3d8b, read-only. Paths are under `unaos/crates/kernel/src/` unless
written in full. No build, no QEMU. Tags: **[code]** read at this sha, **[guess]** reasoned, not read.

Short verdict: the core idea (a ring-3 path syscall on x86 sleeps a tick and re-takes instead of answering -EIO; Busy surfaces
as -EAGAIN; TRUNC over an existing file goes through the existing chain swap) is right and fits the code. The design fails as
written on four points: a killed parked writer leaks the FAT volume lock (and its park slot) until reboot; the 6 s bound is
per CLAIM, not per syscall; the 64-cluster swap limit sends almost every real file on the QEMU stick to a new fallback whose
free costs the same lock hold the swap would; and the fixture's census is FAIL by construction. It also carries three
mechanisms whose need is a guess or redundant (the fairness turn, `reg::holds_any` beside `NoPark`, the in-place zero publish).

---------------------------------------------------------------------------------------------------------------------------

## BLOCKERS

### B1. A task killed while parked is reaped where it stands: the FAT volume lock and the park slot are never given back

[code] x86 retires a killed sleeper from the scheduler, not from its own frame:
* `park_blocked`'s `PARK_SLEEP` arm (`arch/x86_64/sched.rs:6785-6799`) tests `task_kill_armed` under `SLEEPERS[cpu]` and calls
  `reap_killed(task)` instead of queueing the sleeper.
* `reap_killed` (`arch/x86_64/sched.rs:6586-6636`) posts `done_sem`, dooms/releases the address space, `drain_release_dead`, drops
  the Box. It never calls `sync::release_task` nor `lockowner::release_dead`.
* `sync::release_task` -> `lockowner::release_dead` -> `fs::fat::replace::release_dead(tid)` (`lockowner.rs:121`,
  `fs/fat/replace.rs:242-254`) runs only for `Cause::Fault`/`Cause::Oom` (`arch/x86_64/sched.rs:8861`) and the pump-dead path
  (`:9199`). `Cause::Exit | Cause::Kill => {}`.
* `kill_wake_parked` (`arch/x86_64/sched.rs:6705-6731`) moves an already-parked killed sleeper to READY (`make_ready`), so a
  task parked BEFORE the kill resumes in its own frame; but a task whose kill is armed between the park loop's own kill check
  and `sleep_ticks`'s switch (`:3757-3777`) is reaped at the `PARK_SLEEP` arm. So is any re-park after a woken-by-kill resume
  if a park site does not check the kill first (the FAT wrappers' `busy_backoff`, `vol_lock`'s new park, `seq_read`'s 8 re-runs
  each re-entering a claim).

What a reaped parker holds: in `sys_pathwrite` / `sys_pathio` / the swap, the FAT volume slot `VolGuard`
(`fs/vfs.rs:1477`, `:1500`, `:4217-4226`, `:4253`); in every parking syscall, its `ParkScope` table entry; the heap frames
(the request `Vec`, the mount table's boxes). `VOL_LOCK[i]` stays true with `VOL_OWNER[i]` = a dead tid: every later
`vol_lock` on that device waits 4 x `hw_wait_budget()` and answers busy (`fs/fat/replace.rs:207-237`), every FAT mutation
of the root stick (prefs saves, trash, export, ring-3 saves) fails until reboot. That is real here: the design's own
park loop is the first x86 code that sleeps while holding `VolGuard`.

The design must add BOTH:
1. Every park site (the block park loop, `busy_backoff`, the `vol_lock` park) tests the current task's kill BEFORE each
   `sleep_ticks` and answers `Busy` (stop) when armed. This needs a pub probe over `current_kill_requested`
   (`arch/x86_64/sched.rs:6643-6653`, private today). This makes the normal case unwind through the frames (guards dropped,
   heap freed, reaped at the syscall-return boundary).
2. The backstop for the race window: `reap_killed` releases what a parked task can hold —
   `crate::fs::fat::replace::release_dead(task.id)` and the park-slot release (`block::park_release_dead(task.id)`), or the
   wider `crate::lockowner::release_dead(task.id)` if the concurrent review's fix lands it there first (coordinate; one call,
   not two). A heap leak of the reaped frames in that window is accepted and stated.

Releasing the volume slot of a half-done write is the same contract the Fault path already has (`release_task`): claimed but
unpublished clusters leak, an in-place run may be torn; the swap cut between publish and free leaks only.

### B2. The 6 s bound is per claim; it must be per syscall

[code]+[design] §1.5: `t0 = now; loop {...}` in a new fn "beside `masked_loan_wait`", i.e. per call of `claim_xhci_for_io`;
`busy_backoff(t0)` per wrapper call. One `SYS_PATH_READ` of 32 KiB on the QEMU stick (spc=1, the chain re-walked from cluster 1
and the volume re-mounted every call, FINDING §2) makes dozens to hundreds of claims (`fs/vfs.rs:1396-1411`,
`fs/fat.rs:886-914`); `sys_spawn_path` reads a whole image in one `mt.read` (`arch/x86_64/syscall.rs:30843`). With a per-claim
bound one syscall can sleep N x 6 s; a writer then holds `VolGuard` for that long, so §1.5's "vol_lock's 8 s stays above the
6 s park bound" is false. Condition: the deadline lives in the `ParkScope` (set when the scope opens, or at its first park);
the total parked time of one scope is at most `LOAN_PARK_BOUND`; after it, every park site in that scope answers `Busy` at once.

### B3. The 64-cluster swap limit makes the new fallback the main path; raise the limit and drop the fallback

[code] `FAT_REPLACE_MAX_OLD_CLUSTERS = 64` (`fs/vfs.rs:4196`, used only at `:4272`); its stated reason is "the volume lock's
hold stays inside its waiters' budget" (`:4193-4194`). On the QEMU root stick (FAT32, spc=1, FINDING §3) 64 clusters = 32 KiB,
so every old file over 32 KiB answers `Kept(Unsupported)` and takes §3's "in-place zero publish, then free" fallback. Then:
* the lanes mostly exercise the fallback, not the swap (leg T is the only fallback leg);
* for those files the old content is gone at the zero publish, BEFORE chunk 1's data lands, so a refused chunk 1 leaves an
  empty file: the "old file survives a refused save" property holds only for old files <= 32 KiB;
* the fallback frees the same old chain under the same `VolGuard` (`fs/vfs.rs:1515-1517`; `free_chain` is one
  `set_fat_entry` RMW per cluster, `fs/fat.rs:4015-4021`) as the swap's post-publish free (`fs/fat/replace.rs:589-620`). The
  limit therefore buys no shorter hold on this path; it only buys a worse outcome.
Condition: for the TRUNC route and `put_file`'s swap-first, the old-chain limit is removed or raised to cover any FAT file
(`chain_clusters` holds one u32 per cluster: 32 KiB of heap for a 4 MiB file at spc=1). No fixture depends on 64 (grep of
`MAX_OLD`, `fs/fat/replace.rs`). The in-place zero publish is then unneeded for this change (see CUT). The free's cost per
cluster is a separate, pre-existing item (batch `free_chain` per FAT sector): queue it, do not build it here.
If the owner keeps 64 instead, the fallback IS the thing that must be right, and it needs condition C6.

### B4. The fixture's census is FAIL by construction

§6: `busy_census()` prints `-> FAIL iff refused > 0`, `PARK_REFUSED` = "eligible callers past the bound"; §7 prints it "by the
fixture at its end". Leg K forces the bound to 50 ms precisely so an eligible caller is refused: `refused >= 1` at the end of
every passing run. Condition: the census FAIL counts only refusals outside forced legs (snapshot `PARK_REFUSED` before K and
subtract, or K uses a separate counter), and on aarch64, where nothing parks, the census prints `-> skip (no park)` instead of
a PASS with `waits=0`. Also: `crate::tests::defer` runs the body at boot under `tests-at-boot` (`tests.rs:275-284`), so the
x86 legs (R, W, K, P, T, each holding the root stick's loan up to 300 ms, plus fx Busy hooks) run inside `./arroyo test`'s boot;
the legs other than A must be `cfg(target_arch = "x86_64")`, and the fixture must restore the bound override and fx state on
every exit so later fixtures in the same boot see the normal kernel.

---------------------------------------------------------------------------------------------------------------------------

## CONDITIONS (a revision must meet each)

C1. B1-B4 above.

C2. **The park loop re-runs `masked_loan_wait`, not one `take_block_loan`, after each tick.** [code] The block holder re-takes
with no yield between chunks: `read_sectors` loops `read_blocks` per `MAX_BLOCKS_PER_OP` chunk (`fs/fat.rs:886-914`), and each
`read_blocks` drops its loan at return (`drivers/block.rs:1504-1515`). A claimant that wakes once per ms and tries one take
lands in the microsecond put gap almost never. `masked_loan_wait`'s <= 10 ms spin on a published (running) holder
(`drivers/block.rs:4349-4387`) catches that gap whenever the holder's transaction ends inside 10 ms. Each park iteration =
`masked_loan_wait()`; on `Busy`, check kill + scope deadline, `sleep_ticks(1)`, repeat. `this_cpu()` is re-read after every
sleep (the task may resume elsewhere; `masked_loan_wait` already reads `me` itself).

C3. **One guard for "a lock is held at this claim", not two.** `NoPark` in `with_unafs` and `reg::holds_any` cover the same
known case (`MOUNT`, a tracked lock, `fs/unafs.rs:567`, `:748`, `:895`). Keep `NoPark` (exact, local, no `sync.rs` change, no
GATE-LOCKTYPE work) and the preempt-off test; drop `holds_any`. Reason from the code: the registry answers nothing per task
when a partition overflows (`sync.rs:431-436` returns `NONE` and counts a global `OVERFLOW`), so `holds_any` either disables
parking for the rest of the boot after one overflow or misses that hold; it also cannot see raw `spin::Mutex` or the atomic
try-locks (`VOL_LOCK`, `PEND_LOCK` `fs/fat.rs:6885-6894`, aarch64 `NAMESPACE`). Placement is the guard (see §1 below for the
read of every parking path). If the owner prefers the general backstop instead, keep `holds_any` and drop `NoPark`, and
`None` must be per-acquire-failure, not "OVERFLOW ever moved".

C4. **Park-slot table.** 16 task-keyed slots (the `LoanPtpMark` shape, `drivers/block.rs:5079-5109`) are enough for the
concurrency of ring-3 path syscalls [guess], provided: the 17th caller gets today's behaviour, counted in
`PARK_DECLINED[scope]` and said once; a slot is released by RAII AND by the reap backstop (B1.2), else every kill-while-parked
permanently consumes a slot and parking silently ends after 16.

C5. **Write-side answers.**
a. `path_write_as` TRUNC over an existing file: `Replaced` -> `data.len()` and the write loop is skipped; `Kept(Unsupported)` /
   `Kept(NoSuchPath)` -> today's truncate + write; every other `Kept(e)` -> `errno_of(e)` with the old file intact; `Unsure` ->
   -EIO + one line. State in the ledger row the two behaviour changes this makes and accept them: a file with the read-only or
   system attribute (`fs/vfs.rs:4277-4279`) and the flight recorder's own log (`:4264-4268`) are now refused (-EIO), where
   today's truncate rewrote them; the entry keeps its attribute and creation stamp, the mtime is restamped by `slot_put`
   (`fs/fat/replace.rs:84-93`) — today's delete+create made a fresh entry.
b. Sticks under `/volumes` are `RemFat`, which deliberately does not forward `replace` (`fs/removable.rs:604`): every stick save
   keeps today's delete-then-create. State it as a residual (R3b); do not change it here.
c. `put_file` swap-first: same answer table; it is arch-neutral (`fs/vfs.rs:4026-4035`), so on aarch64 it reaches
   `selfdiag::path_fulfil`'s TRUNC (`selfdiag.rs:150`) and the EL0 FAT volume, where the swap re-keys the owner row
   (`fs/vfs.rs:4306-4314`) and defers the old chain with `gone=false` (`fs/fat/replace.rs:606`) instead of today's
   unlink + create (new owner row, name-gone rows). That is FATREPLACE's already-ruled replace semantics, but it changes
   aarch64 ownership after a TRUNC by a granted principal: the pi seat's leg must cover it or the swap-first is x86-only in this
   change.

C6. Only if B3's raise is refused (the fallback stays): after the zero publish the truncate answers `Ok` whatever the free
answers (a failed free is a counted, said leak), else the caller is told the TRUNC failed while the file is already empty.
A cut between the publish and the free leaks clusters (acceptable); it cannot lose data beyond TRUNC's own meaning, because the
publish is the one conditional slot write and nothing after it names the old chain. A Busy before the publish keeps the old file.

C7. **Ring-3 runtime** (`unaos/libs/sys/vein_ring3/src/files.rs`):
a. `read`, `Files::Path` (`:122-136`): any negative after `got > 0` returns the errno, not a short count (one rule, not an
   EAGAIN special case: a short count reported as success is the font-dropped shape for every errno). No double-read or skip
   follows: `read` is offset-addressed and returns either a total or an errno; a caller re-calls from its own offset.
b. `read`, `Files::Open` (`:137-158`): `k < 0` today `break`s and returns the bytes so far as success; same fix. This is the
   aarch64 EL0 surface, where -EAGAIN is the normal busy answer.
c. `size` (`:163-176`): `r < 0` at `off > 0` today returns `off` as the size; it must return the errno.
d. `exists` (`:228-232`): any `r < 0` is "absent". After the retry an -EAGAIN must not read as absent (answer true, or make it
   tri-state). [code] `user-lumen/src/main.rs:1201-1205`, `:1525-1534` builds its conversation index from `exists`; a busy
   probe drops an index entry, and a later save can then take that number with TRUNC over an existing conversation [guess on
   the numbering].
e. The 2 s retry is bounded by a clock, not only by iteration count: on QEMU raspi4b `SYS_SLEEP_MS` is a `yield_now`
   (`arch/aarch64/syscall.rs:7510-7526`), so 100 x "20 ms" is milliseconds there. An iteration cap that may expire early on
   raspi4b is acceptable if stated.
f. The append retry (`:183-225`) retries TRUNC (`Kept(busy)` mutated nothing) and later chunks (a refused first chunk of a
   `write_sectors` run mutated nothing per §2; `write_grow` re-walks the chain it already linked, `fs/fat.rs:3304-3326`, so a
   retried append reuses claimed clusters; an empty file's first claim leaks on retry, accepted).

C8. **prefs** (§4): right and needed — [code] `read_all` returns `None` for a refused `stat` or `read` (`prefs.rs:182-192`),
`read_domain` turns that into `Ok(None)` (`:303-316`), and `load` then leaves the domain at defaults and not held
(`:320-357`); a refused `read_dir` empties `domains_on_volume` (`:286-300`), which can run the legacy migration and its
`save()` (`:338-349`, `:364-366`). Conditions: `read_all_strict` keeps `machine_refused` (`:184`) as ABSENT (B1156's rule), not
refused; `NoSuchPath` alone is absent; a refused listing holds every save AND skips the migration; and a domain held for a
refused READ (not a parse refusal) is re-read once at load after a short sleep (prefs `load` runs in a kernel task that may
sleep) before it is held for the session, because HELD lasts until the next `load` (`:356-357`, `:398`) and a transient busy
would otherwise drop every settings change of that session with only a serial line.

C9. **aarch64 in this change** = the Busy surfacing (`fs/fat.rs:909` fold, `errno_of` busy -> EAGAIN), C7 (which is the
aarch64 remedy: a ring-3 restart with nothing held), C8, and the 3 x unmasked bound. No park, no turn. Leaving the park out is
acceptable for this change only with C7.b in it; PARK-ARM is queued with the finding's "worse there" stated.

C10. `fat_reason` (`fs/fat.rs:4689-4699`) and `fat_err` (`fs/vfs.rs:1226`): `fat_err` already maps `Busy -> Backend("busy")`;
the errno fix is `errno_of` alone. The `fat_reason` word is cosmetic (see CUT).

C11. The kill probe and the reap backstop add `arch/x86_64/sched.rs` (not guarded) to §8's file list; C7 adds nothing outside
`vein_ring3`. The ring-3 texts that call -EAGAIN "the loader refused" (`user-una/src/fs.rs:92`, `user-midden/src/main.rs:245`)
now also mean "the device was busy" on `SYS_SPAWN_PATH`: update the words or state it.

---------------------------------------------------------------------------------------------------------------------------

## 1. Deadlock and lost wake-up, caller by caller (what is held at the claim) [code]

Lost wake-up: none. `sleep_ticks` is timer-driven with no waker (`arch/x86_64/sched.rs:3746-3777`); the sleeper is pushed under
`SLEEPERS[cpu]` and drained at the scheduler's loop top; under `tickless` the idle arm targets the nearest deadline. It resumes
IF=0 (carried), which the syscall needs. The only wake hazard is a masked spinner on the sleeper's own CPU (its drain needs that
CPU's loop): bounded below.

The loan side never waits on the volume lock: [code] a `BlockLoan` lives only inside one block-layer transaction
(`drivers/block.rs:1504-1515` shape, eight holders per the tail note `:4235-4245`) or a controller-only PTP hold
(`drivers/xhci/ptp.rs:1857-1870`); no holder calls into `fs/`. Order is slot -> block loan (`fs/fat/replace.rs:123`). So
"loan holder waits on the volume lock while the volume-lock holder waits on the loan" has no instance: no AB-BA.

| Caller | Held at a parking claim | Who else wants it, and how they wait |
|---|---|---|
| `sys_pathread` (`arch/x86_64/syscall.rs:30706-30763`) | nothing: `vfs_mount_table()` is a per-call value (`shell.rs:7440-7466`); `bootdisk::survey` walks outside `CACHE`/`PENDING` (`fs/bootdisk.rs:587-607`); `seq_read` takes no lock (`fs/fat/replace.rs:269-278`); `mount_source`/resolve/`read_at` take none | — |
| `sys_spawn_path` / `spawn_path_checked` (`:30768-30866`) | nothing: `open_read`, `launch_gate` (copies `FOREIGN` under its lock, then works outside, `fs/apptrust.rs:117-129`), one `mt.read` (`:30843`); `pipe_reserve` and the spawn come after the read | process tables are taken after the read: not held |
| `sys_pathwrite` -> `path_write_as` (`:30899-30963`) | the FAT volume slot (`VolGuard`) in `create`/`write`/`truncate`/`unlink` bodies (`fs/vfs.rs:1452`, `:1477`, `:1500`, `:1539`); inside FAT/DIR RMWs also preempt-off + `FAT_MUTATION`/`DIR_MUTATION` (`fs/fat.rs:1102`, `:1144-1153`) where criterion 2 forbids the park and the wrapper (`:1313-1358`) retries outside | other writers of the same device: a ring-3 one in a scope parks (fine); a kernel task is unmasked and `hlt`s (fine); a MASKED non-scope waiter `spin_loop`s up to 8 s (`fs/fat/replace.rs:231-235`), and if it is on the sleeper's CPU the sleeper cannot wake until it gives up: bounded, answers busy (R5). In x86 `syscall.rs` `path_write_as` is the only FAT mutator (grep of `mt.write(`/`put_file`/`mt.unlink(`), so masked non-scope waiters are kernel masked contexts (panic-screen saves) only |
| swap (`fs/vfs.rs:4240-4335`) | `VolGuard` (re-entrant inside `put_file`'s `fat_hold`, `:4217-4226`); NAMESPACE only on aarch64 EL0 (`fs/fat/replace.rs:356-362`) | as above |
| `sys_pathio` / `selfdiag::path_fulfil` (`selfdiag.rs:81-160`) | as the read and write rows; `resident_read`/`resident_forget` run before any I/O | as above |
| `with_unafs` | `MOUNT` + mask | NoPark: never parks |
| dock launch, prefs, fonts, trash, export | kernel tasks, unmasked: no scope, never park; 3 x unmasked bound | — |
| aarch64 R18 reaper | aarch64 only, `vol_try_lock` (`fs/fat/replace.rs:184-205`), no wait | not reachable from an x86 park |
| VFS mount table / open-file rows | per-call value / aarch64 EL0 rows only; x86 `SYS_OPEN`/`SYS_READ` serve a staged in-memory set (`arch/x86_64/syscall.rs:13325-13345`, `:13510-13530`), no chain held | — |

Raw `spin::Mutex` held across storage I/O on these paths: none found. [code] grep of `spin::Mutex|spin::RwLock` in the kernel
hits `sync.rs` (the wrapper itself), `video/{ceramic,paper,knurl,colour,menubar}.rs`, `drivers/{ec,dwi2c}.rs`,
`arch/x86_64/{acpi,acpi_power,memory}.rs`, `hw.rs`, `prof.rs`; none is on the FAT/VFS/block read or write path. The atomic
try-locks on the path are `VOL_LOCK` (held by design, above), `PEND_LOCK` (SD `sdw` only, always inside DIR = preempt-off,
`fs/fat.rs:6923`, `:6938`), aarch64 `NAMESPACE`. So the four-condition test is sound for THESE paths by reading; it is not a
general proof that a future caller inside a scope holds nothing, and the registry cannot make it one (C3).

## 2. Kill while parked — see B1.

## 3. Writes — see B3, C5, C6. Semantics of TRUNC through the swap vs truncate-then-write, for the callers:
* A program that truncates then writes in chunks: chunk 1 carries `PATH_IO_MAX` = `FAT_REPLACE_MAX_BYTES` = 32 KiB
  (`fs/vfs.rs:4195`), so it always fits; chunks 2.. are offset writes into the swapped file exactly as today. Empty-data TRUNC
  swaps to an empty file (`fatswap_core` skips the claim at 0 clusters, `unaos/libs/fs/fatswap_core/src/lib.rs:277-289`). Same
  observable result.
* File identity: same directory slot, same name and attribute; new first cluster. No x86 handle holds a chain (above).
* name_gone rows (R18): aarch64 EL0 only; the swap uses `gone=false` (the name stays), today's truncate `gone=true`. x86: none.
* Owners: no x86 FAT rows. aarch64 EL0: C5.c.
* Timestamps: C5.a.
* Readers: the publish bumps `FAT_SWAP_SEQ` (`fs/fat/replace.rs:580`), `seq_read` re-runs; a writer that remembered the old
  chain is `Stale` at its publish (`:287-321`).

## 4. Residual R1 and the 6 s
* 6 s = 3 x `hw_wait_budget()` = one holder's legal first-attempt BOT hold (`drivers/block.rs:4243-4245`). As a per-SYSCALL bound
  (B2) it is defensible as the longest a person waits on one save step before being told; as a per-claim bound it is not.
* Safe today: `put_file_atomic` (prefs `save_domain`) only. Safe after the design (with B3): every single-chunk save
  (<= 32 KiB) through TRUNC or `put_file`, old file kept on any refusal. R1-exposed after the design: every multi-chunk save
  (> 32 KiB) at chunk k > 1 and every in-place overwrite — `user-aether/src/store.rs:76`, `user-holocron/src/main.rs:257-273`
  (the credential store), `user-midden/src/fsio.rs:144`, `user-una/src/fs.rs:208-225` (the editor's Ctrl+S), `user-diag`
  `:150`, `:584-620`, `vein_ring3` `append`; plus kernel `put_file` > 32 KiB (R3). All return the errno; the editor shows
  `write <errno>` (`user-una/src/fs.rs:421-425`); the others' UI was not read.

## 5. The turn — see CUT. [code] the need for it (back-to-back re-take) is real in the code, but C2 removes most of it with no
new mechanism; what remains (every holder transaction > 10 ms, so every put is a shed holder's) is the design's own **[guess]**
on QEMU timing, its go-red (4) is a guess, and it changes `take_block_loan` on BOTH arches, the hottest path under every KAT
and the PTP yield windows (`drivers/block.rs:4323-4336`). On aarch64 it is harmful: there a masked EL0 claimant is refused at
once whenever the loan is held (`:4389-4394`), and a fresh turn would also refuse it when the loan is FREE.

## 6. Simpler alternative, compared honestly
"Park only at the top of the four syscalls, then run the body as today" does not work as stated: waiting for the loan to be free
at the top changes nothing (the body makes dozens of claims and meets the next holder mid-body), and readers have no "volume
idle" to wait for (they take no lock). The workable top-only variant is RESTART: run the body; if it answers Busy, sleep with
nothing held and re-run the whole body, to the bound. It needs no ParkScope, no NoPark, no kill/reap work, never sleeps holding
`VolGuard`. It is correct for reads, `SYS_SPAWN_PATH`, and TRUNC through the swap (`Kept(busy)` mutated nothing). It is worse
for progress (a body must complete ~100 claims with no refusal, so it waits out any streaming competitor) and it cannot save an
in-place or appending data run refused mid-run (still torn). Conclusion: the per-claim park is the better behaviour and is
safe on these paths given B1, B2, C2-C4; restart is the honest fallback if B1's sched.rs change is refused. C7 is that restart,
done in ring 3, and it is all aarch64 gets.

## 7. -EAGAIN to ring 3 — see C7, C11. [code] No ring-3 path reader or saver treats -EAGAIN specially today (grep: the EAGAIN arms
in `user-midden`, `user-stria`, `user-una/console.rs`, `vein_ring3/net.rs` are pipes, audio and sockets). Every hand-spelled
caller gives up on any negative (R4).

## 8. prefs and the census — see C8, B4. Existing lanes do not print the census, so nothing goes red at once on aarch64 from the
census itself; the fixture's x86 legs would, unless cfg'd (B4).

## 9. aarch64 — see C9.

## 10. Files
§8's list plus `arch/x86_64/sched.rs` (C11); minus `sync.rs` (C3) and the turn's edits. Guarded files: none of `video/player.rs`,
`keymap.rs`, `una-abi`, `drivers/xhci/mod.rs`, quartzite, bandy, `video/text.rs`, `audio_core` is needed by the design or by
these conditions. `una_abi::EAGAIN` already exists. The fonts fix stays "from below" (3 x unmasked bound) with `text.rs`
unchanged.

---------------------------------------------------------------------------------------------------------------------------

## CUT (remove from this design)
1. **The fairness turn** (`LOAN_TURN`, `LOAN_TURN_AT`, the `take_block_loan` refusal on both arches, its TTL, `TURN_POSTS`,
   `TURN_EXPIRED`, go-red 4, leg R'). Replace with C2. Build it only if `PARK_MAX_MS` / `PARK_REFUSED` from the fixture or a lane
   show starvation, as its own row.
2. **`reg::holds_any`** and criterion 3 (or `NoPark`, if the owner keeps the registry instead; never both) — C3. `sync.rs` then
   stays untouched.
3. **The in-place zero publish** in `FatBackend::truncate` — unneeded once B3 raises the limit; the ring-3 TRUNC route no longer
   reaches truncate on the FAT root. Queue it as its own row for the remaining kernel truncate callers (`install/abimage.rs:90`,
   `:242`, `arch/x86_64/linuxabi/sys3.rs:224-231`, `fs/bootlog.rs:151`, `fs/rootacl.rs:224`).
4. **Anything on aarch64 beyond C9**: the 3 x unmasked bound stays; no turn there (harmful, §5).
5. **The `fat_reason` "busy" word** (optional): cosmetic; `fat_err` already says `busy` on the VFS path (`fs/vfs.rs:1226`). Keep
   only if it is the one-line arm.
6. **`PARK_DECLINED[lock]`** with criterion 3.

## NOT CHECKED
* Whether the lock registry is armed before the first ring-3 syscall (moot if C3 drops `holds_any`).
* `bootdisk::bind`'s and `walk_and_witness`'s callees past the first frame (no lock seen at `fs/bootdisk.rs:1341-1600` by grep).
* `with_unafs`'s internals beyond the design's citations; native UnaFS roots on x86.
* Whether a woken sleeper can be stolen to another CPU before it resumes (`try_steal`); nothing found that depends on it.
* The UIs of aether, holocron, midden, diag on a save error.
* aarch64 EL0 `sys_write` retry semantics after -EAGAIN (whether a refused EL0 write mutated nothing).
* The Orin `sdmmc_tegra` path; the Pi microSD (`drivers/emmc2.rs`) beyond the design's citation.
* QEMU timing: whether healthy transfers exceed 10 ms often enough that C2 still starves (the only open question the turn answered).
* Every design line number not cited above.
