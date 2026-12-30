REVIEW: PASS WITH CONDITIONS

BLKBUSY, `git diff 7b3ecf991..9f45af333`, branch exec-blockbusy, code tip b4a42149a. Read by sha in the worktree
`/home/pmes/src/github.com/pmes/exec/blockbusy` (HEAD 9f45af333, clean). No builds, no QEMU; logs read with awk.
Kernel paths below are under `unaos/crates/kernel/src/`.

The FAT half (parking, swap, backstop, errno, fixture) is built as designed, and my ten conditions are met as
written. Three code fixes are needed before the merge (C1-C3), all small, plus one type-check nobody has run (C4) and
corrections to words (C5, C6). C1 is a hole in the design that I missed in MEASURE-R2.

# CONDITIONS

## Before the merge: code

**C1. A park can happen while the UnaFS commit ticket is held.**
- Path: `with_unafs_write` (`fs/unafs.rs:4171`) takes `TICKET`, and `run` calls `write_phase` (`:4240`) with MOUNT released
  and outside `with_unafs_arm`. `NoPark` lives only in `with_unafs_arm` (`:896`), so it is not held there. On a
  UnaFS root behind xHCI (`handle_write` -> `write_block` / `write_block_usb`) a ring-3 path write that is refused in the write
  phase now sleeps, up to about 6 s, owning the ticket. Before this change a masked claimant never slept there.
- Consequence 1, contention: every other masked UnaFS call, reads included, meets a foreign ticket and answers Busy at once
  (`ticket_wait` -> `pause` false, `:4060`, `:4045`); every unmasked one, the render task included, waits up to 1500 ms.
- Consequence 2, death: if the kill is armed between the probe and the sleep publish, the PARK_SLEEP arm reaps the task
  (`arch/x86_64/sched.rs:6804-6807`). `reap_killed` returns the FAT slot and the park slot only. It does not call
  `sync::release_task`, which is the only road to `splitwrite::release_dead`. The ticket then stays with a dead tid and UnaFS
  refuses for the rest of the boot. The window is short, but it is the same window the FAT backstop and leg X2 were built for.
- Fix: one line, `let _np = crate::drivers::block::NoPark::hold();` in `with_unafs_write` after the ticket is taken (the
  count nests with the inner hold). A refused write phase then falls to today's `Flip::Whole`. Do NOT add
  `splitwrite::release_dead` to `reap_killed`: it spins on MOUNT for up to 1500 ms and prints, on the scheduler stack at IF=0.
- Also update the comment at `drivers/block.rs:5529` and BP-storage-30, which describe `NoPark` as `with_unafs`'s only.

**C2. Lumen's fallback scan can run 9999 steps on a failing disk.**
- `user-lumen/src/main.rs:1524-1537` probes `hist_exists(k)` until 8 misses in a row, up to `SEQ_MAX` = 9999. The listing
  failing with nothing read (`r < 0`, `got == 0`, not ENOENT) is what leads there.
- `files::exists` now answers true for every errno except ENOENT / ENOTDIR, so on a disk that answers -EIO or -EAGAIN `miss`
  never grows. With -EIO the index fills with 9999 conversations that do not exist, and the title loop then reads each. With
  -EAGAIN each probe costs the client's 2 s and can cost the kernel's 6 s as well.
- Before the change the same disk ended the scan after 8 probes.
- Fix: in this loop use the errno, and stop the scan at the first one that is not ENOENT / ENOTDIR. The new `exists` is right
  for its other callers.

**C3. One refused listing of `settings/` costs the user their settings for the whole session.**
- `prefs.rs` `load()` re-reads a refused DOMAIN once after `reread_wait`, but takes a refused LISTING as final: defaults are
  used and `LIST_HELD` refuses every save. `load` runs once per login (`ensure_loaded`, `:429`), so one busy moment at login
  lasts until the next login. The boot is when the stick is busiest.
- Holding the saves is right; giving up on one try is not.
- Fix: `domains_listed()`, and on `Err` one `reread_wait()` and one more try, as for a domain.
- Same function, smaller: the legacy `preferences.toml` is still read with `read_all`, where refused reads as absent. A later
  save then makes a domain file, and the migration (which needs no domain files) never runs. Use `read_all_strict` there and
  treat `Err` as `list_ok = false`.

## Before the merge: evidence

**C4. The code in C1's area has not been compiled for x86.** The recorded x86 type-checks (`chk.sh`) use
`ehcihid,kbdwit,sdw,sdhcblk,smolnet,sdwrite` with and without `witness`; the lane's banner shows no `wc` and no `unafs`; the
serial log says `no-unafs-volume`. `splitwrite` is `x86_64 + wc`, and `unafs` is an optional x86 feature. Type-check x86
with the metal desktop set (it must include `wc` and `unafs`) after C1. After C1-C3, one x86 lane run with BLKBUSY-FX,
BLKBUSY and FATREPLACE green; that run may also carry C5's go-red.

## Words, and work that may follow the merge

**C5. Say what each run showed.**
- (a) Leg K: it tests "the bound is spent -> -EAGAIN, a busy `stat` is not a missing file, old bytes intact". It does not
  reach the swap or the run funnels. README and the leg's comment should say so.
- (b) Go-red 1 at 4ec4747af is acceptable: `git diff --stat 4ec4747af..b4a42149a` is `fs/fat/replace.rs` alone, +19 -2, leg A.
  Repeat it when the bench has `sfdisk` again; it does not hold the merge.
- (c) FATREPLACE on aarch64 needs a FRESH FAT stick, at the tip and at 7b3ecf991. Owed; see "The aarch64 red".

**C6. LEDGER SR10274 claims more than the code does.** Add these sentences:
- "On a UnaFS root a busy device still reaches ring 3 as -EIO": `unafs_err` (`fs/vfs.rs:1654`) maps every `MountError`, Busy
  included, to `Backend("unafs-mount")`. So there is no client retry and no "the disk stayed busy" there. Queue the mapping
  as its own row; every UnaFS caller would see the change.
- "On a full FAT volume, a TRUNC or `put_file` over an existing file can answer -ENOSPC with the old file kept, where
  truncating first could have made room."
- "aarch64 `put_file` over a name whose `stat` was refused now answers busy; it used to go on to create."

# MY TEN CONDITIONS FROM MEASURE-R2

| # | Subject | Reading |
|---|---|---|
| 1 | Wall-clock deadline from the first refusal | Met. `busy_park` stores `arch::ms() + bound` once, clears it on scope open and drop. |
| 2 | Silent reap backstop | Met. Atomics only, no print, no lock wait. |
| 3 | Leaked swap said and counted | Met. `swap_answer`; Unsure is excluded and has its own line. |
| 4 | Kill probe before every sleep, one sleep site | Met. The only `sleep_ticks` of the change is in `busy_park`. |
| 5 | The prefs re-read wait cannot hang | Met. aarch64 `arch::ms` is CNTVCT / CNTFRQ (`arch/aarch64/mod.rs:339`), not ticks. x86 sleeps at count 0, else spins on `arch::ms`. The listing is not re-read: C3. |
| 6 | Client retry in real time, with a backstop | Met. `now_ms` converts through `getinfo_ticks_to_ms`; 100 tries at most. |
| 7 | Leg X with a real kill | Met. X1 unwinds through the probe; X2 is reaped in place and go-red 3 turns it red. |
| 8 | A file over the old 64-cluster limit, swap asserted | Met. 40 KiB file, `swaps=1`. I did not check that the lane's image has one sector per cluster. |
| 9 | FREECHAINBATCH queued with its cost | Met. The row names 16384 RMWs under `VolGuard` at IF=0 and calls it the next storage row. |
| 10 | Guarded files, scope | Met. 13 code files, none of them guarded (list below). |

# THE TEN DEPARTURES

1. Three-way `ParkStep`: accept. The RMW wrapper needs to tell Stop from NotMine.
2. `park_release_dead(tid, vol_freed)`: accept.
3. Extra census fields: accept.
4. `why=inelig` only on giving up: accept; less noise.
5. Busy `stat` answered busy: accept. TRUNC's part is x86-only, `put_file`'s is both arches (C6). The MKDIRS loop beside it
   still reads any refused `stat` as missing and calls `create`. `create` looks the name up first and answers "exists", so no
   duplicate is made; the worst case is a wrong -EIO. Optional: the same `is_busy` arm there.
6. aarch64 50 ms spin: accept.
7. X1 / X2, the contender taking the slot itself: accept. Park, probe, unwind and backstop are the shipped code. A park
   inside `replace` or `write_grow` is not exercised; the README says so.
8. Leg P with bound 0: accept. It tests the swap's Kept(busy). Park-then-succeed inside a swap is not tested by it.
9. Leg A on every arch, with the run funnels called directly: accept. This is what makes go-red 2 red.
10. Fixture at the tail of `fs/fat/replace.rs`: accept.

# THE REAP BACKSTOP (`arch/x86_64/sched.rs:6633-6634`)

- Tid reuse: not a risk. `NEXT_TID` only grows, and both releases compare the recorded tid before clearing.
- Context: scheduler stack, IF=0, before `drop(task)`, so the id is read from a live Box. The PARK_SLEEP arm drops the
  sleeper lock before calling it.
- Order: the FAT slot goes back first, then the park slot. A new holder cannot be cleared by a late release.
- An armed sleeper already on the list is woken and resumes, meets the probe and unwinds with its Drops. Only the
  probe-to-publish window is reaped in place.
- What it does not cover is the UnaFS ticket. C1 removes the need.

# PARK SITES AND WHAT IS HELD

| Site | Held across the sleep | Reading |
|---|---|---|
| claim, FAT reads | nothing | fine |
| claim, FAT writes under a verb | `VolGuard` | by design; given back on death; other waiters are bounded |
| `rmw` | `VolGuard`; FAT / DIR lock released first | fine; preempt-off spans answer NotMine |
| `vol` | nothing yet | fine |
| swap publish on the internal SD card (`PEND_LOCK`) | not reached | SDHC takes no xHCI claim |
| `ns_enter` | not on x86 | aarch64 only, which never parks |
| UnaFS under MOUNT | not reached | `NoPark` |
| UnaFS split read (`read_extents`) | nothing | MOUNT released, no ticket on reads |
| UnaFS split write (`write_phase`) | **`TICKET`** | **C1** |
| `sys_spawn_path` tail (`launch_gate`, `appres::sight`) | nothing seen | the registry locks I read are statement-scoped. `sight` can write attributes, so it reaches C1's site. I did not trace all of `spawn_user_image_bg_inner`. |

# THE TRUNC SWAP (`arch/x86_64/syscall.rs:30920`)

| Answer | Result | Reading |
|---|---|---|
| Replaced | returns `data.len()`, no second write | right |
| Kept(Unsupported), Kept(NoSuchPath) | `truncate(0)` + write loop | right; UnaFS, `RemFat`, long names, chains over the bound |
| Kept(busy) | -EAGAIN, old file intact | right |
| Kept(Denied) | -EACCES | right |
| Kept(NoSpace) | -ENOSPC, old file intact | right, and new behaviour (C6) |
| Kept(held, read-only, changed, io) | -EIO, old file intact | right; the read-only case is in the ledger |
| Unsure | -EIO and one line | right; never reported as saved or as kept |

Busy inside the swap's own steps is sound. `claim_run` and `set_fat_entry_inner` roll written FAT copies back and answer Io if
the rollback fails, so a Busy there means nothing changed. A Busy on a later run of the new chain's data becomes a device
fault, so the core abandons the new chain and answers Kept. One limit: an in-place write over several runs can answer
-EAGAIN after an earlier run landed. A retry writes the same bytes at the same offset, so it is harmless to a caller that
retries; the RING3SAVEBUSY row already names the torn case for one that does not.

# GO-RED 2 AND LEG K

K stays green because its first device access is `mt.stat`, a single-sector read. `read_sector` already kept Busy before this
change and the go-red folds only the run funnels. The call is refused before the swap begins. K is a valid test of the bound
and of departure 5, not of the fold. The fold is covered by leg A at b4a42149a (red: `run_read=io run_write=io`) and the
swap's Kept(busy) by leg P. Coverage is adequate; the design's prediction was wrong, and C5(a) fixes the words.

# THE AARCH64 RED

By reading, this change does not cause it, and the reused stick explains both failing legs:
- `stagechoice`: `spacer_dir` builds FRSCH so that the FIRST save of FRPLC.TXT needs a spacer. On the reused stick FRPLC.TXT
  is already there, so `replace` swaps the existing entry, no spacer is written, the callback never fires, and the leg is false.
- `stalewriters` (a): `create_in_dir` (`fs/fat.rs:3444`) does not look for the name first, so a second OCC.TXT is added to FRSTW.
  `locate_in_dir` finds the old one, its offset differs from the new one, and the leg answers `bad`.
- `spacer` stays true on the same stick because that leg does not require a spacer write to have happened.
- The suspects: neither leg has an old chain near 64 or 16384 clusters; both call `replace` or the FAT layer directly, not
  `put_file`; and neither arms a Busy.

One thing I cannot explain by reading: the fault tally is `replaced=27 kept=21 unsure=4` on aarch64 against `33 / 16 / 3` in all
the x86 runs I compared. `mixed=0` in both, so no case broke the contract. The stick or the arch may be the reason. That is why C5(c) asks for
the base commit too: same tally at 7b3ecf991 and the tip on fresh sticks closes it.

# GUARDED FILES

Untouched. The code files changed are `arch/x86_64/{sched,syscall}.rs`, `drivers/block.rs`, `fs/{attrsys,fat,unafs,vfs}.rs`,
`fs/fat/replace.rs`, `prefs.rs`, `user-lumen/src/main.rs`, `user-midden/src/main.rs`, `user-una/src/fs.rs` and
`vein_ring3/src/files.rs`. None of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, audio_core.

# LIMITS OF THIS REVIEW

Reading only. C1's two consequences are traced through the code, not observed: no run had a UnaFS volume. The builder's
"Not run" list stands (metal, a full scope table, a leaked swap, `rmw` / `vol` under real contention, the prefs and client
retry paths).
