# FOR S3 — what the kernel step must do with the UnaFS result contract

Rewritten whole by UNAFSCONTRACT3 (LEDGER SR10250) after the third independent S2 review; it replaces the SR10246 version.
The crate API: `unafs::fs::{Replaced, Landing, Standing, Doubt, CommitError, CommitFate, CommitStats, OpAgain}`;
`UnaFS::{commit_answer, stage_answer, flip_answer, standing, resolve_doubt, commit_stats, superblock, device, into_device, read_block_raw}`;
`unafs::storage::Latch`, `unafs::FileDevice`.
`UnaFS::doubt()` and `UnaFS::resolve()` are removed (section 2); the fields `UnaFS::device` and `UnaFS::superblock` are crate-private.
The only kernel lines this arc edited are the D6 field accessors (listed in NOTES.md, UNAFSCONTRACT3 section); every one is line-neutral.
Kernel line numbers are read at ab81964f8 in `unaos/crates/kernel/src/fs/unafs.rs` unless another file is named.
A host model of the split driver on this contract is `split_drive` in `unaos/libs/fs/unafs/tests/common/replace_harness.rs`.
The design: `contract3-design.md` here (MEASURE: PASS after two FAIL rounds).

## 1. The device contract, and what each machine's driver does today

The contract (stated on `BlockDevice` in `unaos/libs/fs/unafs/src/storage.rs` and on `Doubt`); every answer about the medium holds only under it:
- W: a write that returned Ok is what later reads of that block return until it is written again; it is durable (survives a power cut) only after a flush that returned Ok.
- F: `flush` returns Ok only when every write issued before it is settled on the medium: each write that returned Ok is on the medium, and each write that returned an error is on the medium in some form (whole, torn, other bytes) or will never reach it.
- R: a read returns the bytes on the medium, or the bytes of a write that returned Ok and is not yet flushed; an error is an error, never other bytes.
- SR10246's clause E ("a write that errors did not and will not land, or the device fails every later call") is dropped: every answer is decided after a flush that returned Ok, so F carries what E carried, and E forbade a harmless case (a write that errored after reaching the medium with the device still up, the AHCI read-back mismatch below), which the crate answers correctly.
- The suite shows it: `Mode::ErrAfter` and `Mode::Torn` with the device left up (replace_logic, replace_cache, replace_review, replace_review2, replace_review3 x4) are writes that errored and reached the medium with no device failure; every such run is judged against the medium and passes.
- Crash consistency (a remount finds the old tree or the new) also assumes S: each 512 B sector a write covers lands whole (the old bytes or the new) or not at all. The root flip is one sector (the kernel adapter's single-sector write); a block-0 rewrite is eight.

`SdSectorDevice::flush` (fs/unafs.rs:372-375) issues a real flush only for an `ahciroot` AHCI port and the NVMe (:373); for every other handle it returns Ok at :374.
The comment above it (:361-371) says every write is synchronous to the medium; the table shows where that is false today, and S3 must correct that comment.

Per driver, against W, F, R (the SD specification's write busy bound is 250 ms for SDSC/SDHC and 500 ms for SDXC):

- Pi, `drivers/emmc2.rs` `write_block_512` (:798-865), handle Global under `baremetal`:
  - W kept: the DAT0 wait (:857) and CMD13 (:861-863) run before Ok.
  - F broken: the DATA_DONE timeout (:843-845), a data-phase error (:848-850) and the programming-busy timeout (:857-859) return Io while the card may still program the block, and the next flush is the no-op Ok.
  - A CMD13 failure after DAT0 released (:861-863) is an error whose block is already settled: F kept there.
  - R kept by the mount device (fs/unafs.rs:308, :354-357 refresh or drop the read-ahead window on every write).
- rMBP card, `drivers/sdhc.rs` CMD24 `write_block_512` (from :2746) and CMD25 (from :3596), handle Sdhc:
  - W kept: DAT0 wait, CMD13 error mask and CURRENT_STATE `tran` (:2899-2916, :3771-3790).
  - F broken: CMD24 transfer-complete timeout (:2847-2857), data error (:2860-2867), programming-busy timeout (:2873-2884), CMD13 state not `tran` (:2909-2916); CMD25 the same at :3716-3727, :3730-3740, :3746-3755, :3782-3790.
  - Each returns Io while the card may still program; `abort_data_transfer` (:1661-1665: CMD12 and a host CMD/DAT reset) does not stop the card's programming; the next flush is the no-op Ok.
- rMBP with `ahciroot`, `drivers/ahci.rs` `issue_f` (:460-560):
  - A command timeout marks the port (:543) and stops it (:549); every later command is refused at :462, so no flush answers Ok this boot: F kept.
  - A task-file error (:552-557) is a completed command: F kept (ATA semantics; not checked on metal).
  - The read-back mismatch (`drivers/block.rs` `ahci_port_write` :3749-3757) errs with the port up: F kept (the next FLUSH CACHE EXT, issued by `flush_at` ahci.rs:1017 through `issue_f`, reached by block.rs:3718-3721 and fs/unafs.rs:373, settles it). It broke only the old E.
  - W's durability rests on F, that is on the drive honouring FLUSH CACHE EXT.
- Orin, `arch/aarch64/sdmmc_tegra.rs` `write_block_rw` (:3752-3811), reached by `tegra_sd_write_block_512` (:3817-3833) and `drivers/block.rs` `tegra_sd_write_through` (:2536-2551) under `sdwrite`, handle SdMmc:
  - W broken: no CMD13 after CMD24, so a programming-phase failure (ECC, generic error, write-protect skip) returns true (:3803-3810) and the write answers Ok while the block is not on the card.
  - F broken: the DAT0 busy bound is `DATA_TIMEOUT_MS` = 200 (:499, used at :3806), below the specification's 250 ms (SDHC) and 500 ms (SDXC); the WRITE_RDY and DATA_DONE timeouts (:3783-3786, :3793-3796) and a data error (:3799-3802) return false while the card may still program; the next flush is the no-op Ok.
- Zenbook NVMe, `drivers/nvme.rs` `submit` (:204-260):
  - A timeout sets `DEAD` (:240-246) and every later command is refused (:206-211): no flush answers Ok this boot, F kept for the boot.
  - The timed-out command is not aborted and can still complete before power is lost; the next boot's resolve reads the medium as it is then.
  - The read-back mismatch (`drivers/block.rs` `write_blocks_nvme` :4079-4085) errs with the controller up: F kept (NVM Flush, nvme.rs:720-727 through block.rs:4107-4109, settles it).
- USB mass storage (the x86 boot stick on the Global handle, `drivers/block.rs` `write_block` :1413-1431; the Pi's Usb handle; any UnaFS volume on a USB disk, an Orin root on USB included):
  - No SYNCHRONIZE CACHE anywhere under drivers/ or fs/ (grep: 0 hits; control: `storage_write10` at drivers/xhci/mod.rs:12185); the flush is the no-op Ok.
  - W's durability and F broken for a device with a volatile cache: an Ok WRITE(10) may be lost at a cut after the crate answered Landed.
  - A WRITE(10) that fails or times out (:1423-1430) may land later, after the no-op flush answered Ok.

The false answer a person can be given TODAY by the code on the base (the kernel before S3, which turns any commit `Err` into a failed operation):
- Pi: a slot write that times out and then lands is read back as the old root after the no-op flush; the crate answers NotLanded, the kernel says "not saved" while the save reaches the card; the instance then reuses blocks the landed root references (corruption after reboot).
- rMBP card: the same as the Pi, on the CMD24 and CMD25 failure paths listed.
- rMBP with ahciroot: none from the device under the contract; the kernel says "save failed" for a slot write in doubt (port marked, crate answer Unknown), which is false when the drive completed the write.
- Orin: "saved" (Landed) for a slot write the card rejected in its programming phase; "not saved" (NotLanded) for a write that took 200-500 ms and landed, with the block-reuse risk after it.
- Zenbook NVMe: "save failed" for a timed-out slot write that completes (the crate answers Unknown, which is true; the kernel's reading is what is false).
- Any machine writing UnaFS through USB: "saved" for a save the device's cache loses at a cut.

What each kernel path must do (S3; driver work needs metal):
- emmc2 and sdhc CMD24 / CMD25 timeout and error paths: before returning the error, wait (bounded, at least 500 ms) until DAT0 releases and CMD13 reports the card out of `prg`; or make `flush` do that wait after any write error since the last flush and answer an error when it cannot; or mark the card failed (every later command refused) as AHCI and NVMe do.
- tegra: add CMD13 after CMD24 (error mask and CURRENT_STATE), raise the DAT0 bound to at least 500 ms, and apply the emmc2 rule to its timeouts.
- USB: issue SYNCHRONIZE CACHE (10) in `flush` for the Usb and Global-USB handles, and apply the same rule to a failed or timed-out WRITE(10).
- Read-ahead (clause R): `ra_sync` (:4147-4153) is the rule on the split path; a resolve and a read view must not read through a window filled before a write that went through another device.

The host `FileDevice` (crate side, done here): the first write or flush error latches the file for the rest of the process (`Latch` plus a process registry keyed by (st_dev, st_ino)); every call of every value on that file then fails. A new process opening a file after a write error is outside the contract (Linux reports a writeback error only to a descriptor open at the time).

## 2. The answers, and whose doubt it is

- The rule: the verb's or call's own answer is final; resolve only a doubt that the answer itself carried; `standing()` decides only whether the instance may be used again (Settled: yes; Poisoned or Unknown: discard it).
- A `Doubt` reaches a caller only inside the answer of the call that issued the commit: `Replaced::Unknown { doubt }`, `CommitError { fate: CommitFate::Unknown(doubt) }` (and `Landing::Unknown`, the same doubt handed back by its resolve).
- `UnaFS::doubt()` / `UnaFS::resolve()` are gone: the instance's pending doubt could be the v6 -> v7 migration's second commit (after the save answered Landed), a version drop's commit (before the save answered NotLanded), or `snapshot_drop`'s drain commit (after the drop landed); resolving it would report another commit's fate as the save's (the review's x8; tests/replace_review3.rs x8 holds all four shapes).
- `UnaFS::resolve_doubt(&doubt)` resolves an answer's own doubt through the instance's device (partition span and cipher included); it takes the doubt as an argument and settles that commit only.
- `Replaced::Landed`, `commit()` Ok, `commit_answer` Ok, `flip_answer` `Ok(Landed)`: the commit's tree is the active tree on the medium, durably — its slot write and a flush after it returned Ok, or a flush after the failed write returned Ok and the read-back holds the active record and every block of the commit's identity.
- `NotLanded` only for N1 (no root-slot write issued) and N2 (a failed slot write, a flush that returned Ok, the old record active).
- `Unknown { doubt }` / `CommitFate::Unknown(doubt)`: this call's slot write is in doubt; a resolve of THAT doubt settles it when it can.
- Under the device contract, and with nothing writing the volume outside the crate's commits, a resolve (early or late) answers Unknown or the truth: a false Landed would need a SHA-256 collision (the identity is SHA-256 of each written block, RAM only; SR10246's 64-bit digest had a second preimage the review solved in one step).
- `CommitFate::Refused`: the instance was not Settled when the call began; it wrote nothing and says nothing about what was staged before.
- `Landed` can come with the instance Poisoned (the reload after a read-back landing failed) or Unknown (the migration's second commit); `NotLanded` with the instance Unknown (a version drop's commit in doubt, cause `MustRemount`). The answer stands; the standing only decides that the instance must be discarded.
- `CommitStats::commits`: every landed commit, however settled. `CommitStats::slot_writes_issued`: every root-slot write, counted before it is called.

The Result ops (`Result<_, FileSystemError>`), read with `commits` taken before the call:
- Single-commit ops (every Result op except the multi-commit ones below): `Ok` = the commit carrying the change landed.
- `Err` with cause `MustRemount`, or with standing Settled or Poisoned = it did not land.
- `Err` with standing Unknown and a cause that is not `MustRemount` = that commit is in doubt and no answer carries its doubt: the person is told "may or may not have been applied".
- `commits` moved across an `Err` = only version-drop commits landed (versions, never the op's file).
- For a resolvable answer the kernel runs the op with autocommit off, the hold off and nothing staged before, then `commit_answer()`: valid for create_inode, write_data, truncate_data, mkdir, create_file, create_files_batch, set_attribute, unlink, rmdir, rename, remove_attribute, set_times, restore_version, name_index_build_step, name_index_mark, name_index_drop, reclaim_enqueue.
- NOT for the ops that commit themselves whatever autocommit says: snapshot_create, snapshot_drop_enqueue, snapshot_drop, reclaim_drain, sync_metadata, reindex_names, fsck(true), recover, grow, grow_interrupted_before_superblock, migrate_interrupted_before_superblock.
- Multi-commit ops (measured: tests/replace_review3.rs `multi_commit_census`):
  - `snapshot_drop` (enqueue commit carrying the drop, then drain commit): `Ok` = both landed; `Err` with `commits` moved = the drop is on the medium (the blocks drain at a later `reclaim_drain` or the next mount); `Err`, `commits` unmoved, standing Unknown, cause not `MustRemount` = the enqueue commit is in doubt ("may or may not"); any other `Err` = the snapshot is still on the medium. Enumerated over every write fault, five modes, three read-back states, v7 and v6 (`snapshot_drop_every_fault_by_the_counter_rule`).
  - `grow`, `fsck(true)`, `recover`: `Err` with `commits` moved = a commit of theirs landed (a new mount and the op again finish it); `Err`, `commits` unmoved, standing Unknown, cause not `MustRemount` = their first commit is in doubt; any other `Err` = none landed.
  - `reclaim_enqueue` is one commit (the census), not a multi-commit op.
  - On v6 every committing op's commit is the migration's two; the first carries everything, and a failure of the second cannot change the answer.
- `set_key_slot` / `replace_key_slot` are not commits: `Ok` = block 0 written and flushed; `Err` = under S, block 0 holds the old or the new slot.
- `mount` commits (the reclaim drain): an `Err` mount may have landed it; an `Ok` mount may hand back a Poisoned instance (the drain landed by read-back and the reload failed). Read `standing()` after every mount and use only a Settled instance.

## 3. The restart fence (UNAFSTXN, `with_unafs_attempt` :792)

- Today: `commits_before` (:826), `durable = commits != commits_before` (:829); `busy && !durable` (:845-866) discards the mount (`*guard = None`) and returns `Attempt::Restart`, and `with_unafs` (:895) runs the closure again.
- `commits` counts read-back landings (SR10246), so the fence no longer restarts after a landed commit.
- It still restarts after a slot write whose fate is NotLanded (N2) or Unknown, which do not move `commits`: the instance is discarded and the closure re-runs, which can double-apply a non-idempotent op (a create that landed answers FileExists on the rerun).
- The rule S3 must implement: read `slot_writes_issued` beside `commits` at :826, and restart only when `slot_writes_issued` did not move across the closure AND `fs.standing()` is Settled.
- When `slot_writes_issued` moved: the closure's own answer stands; if the instance is not Settled, section 5 applies inside the same hold.
- A Busy during the bind (`bind_in_hold` :806, `Attempt::Restart` :814): the mount's reclaim drain can commit; a restart re-mounts and re-drains, which drains nothing when the queue is empty; no user data rides that commit.

## 4. The two write paths

- Autocommit path: `with_unafs_write` (:4171) falls back to `with_unafs(f)` when there is no task id (:4172-4174) or the ticket is already this task's (:4175-4177); on aarch64 and every non-`wc` x86 build `with_unafs_write` IS `with_unafs` (:3996-3997).
- On the autocommit path the verb's own answer is final: `Replaced::Landed` / `NotLanded` / `Unknown` exactly as the crate gave it, never re-derived from a later commit, a counter, or the standing.
- Split path: `splitwrite::run` (:4191).
- HOLD 1 (:4195-4219): the op under `FreshHold` answers `Staged`, `RunAgain` or an error answer (`NotLanded`; never `Unknown`: the op commits nothing). An error answer is final.
- The stage: replace `fs.commit()` at :4208 and :4211 and `fs.stage()` at :4212-4215 with `commit_answer()` / `stage_answer()` and carry the `CommitError` out of the hold beside `r`.
- `Stage::Whole(Err(e))` (:4234) then maps: `CommitFate::NotLanded` -> `Replaced::NotLanded { cause, unwound: true }`; `Unknown(doubt)` -> `Replaced::Unknown { cause, doubt }` when the stage carried the op, and NotLanded when it carried only a version drop (below); `Refused` -> NotLanded about this call, and the instance is discarded (section 5).
- A flip answers only for what its `StagedCommit` carried:
  - after `RunAgain` (replace_data / replace_fresh, which never chunk) or `take_again()` with `drop` and no chunk cursor (`OpAgain::chunk()` false: a write that is not chunked, or a drop before its first chunk landed): only the version drop; if its flip does not land (NotLanded, or Unknown with a doubt), the op has not run: answer NotLanded, the old file untouched;
  - after `take_again()` with `drop` and a chunk cursor (a chunked split `write_data`): the drop; if its flip does not land, the write as a whole is NotLanded and the file holds its old contents plus the prefix the earlier chunks landed;
  - after a HELDCAP chunk: that chunk, a prefix of the write.
- `Stage::Done` (:4222) with `r = Staged(_)` when `MOUNT_DISCARD` is set (the K9 discard, :4205): the staged replace goes with the mount; the answer is NotLanded, never `Ok(r)`.
- HOLD 2 (:4245-4262): replace `fs.flip(&s)` and `fs.commit()` (:4248, :4252) with `flip_answer` / `commit_answer`. `Ok(Landed)` (a read-back landing included) -> `Landed(v)` with `v` from `Staged(v)`; `Ok(Restage)` -> the whole commit's answer; `Ok(Lost)` -> rerun as today; `Err` mapped as for the stage.
- `Flip::Err(e)` (:4288, commented "nothing landed") and `Some(Err(e))` (:4299) must stop treating every error as nothing landed.
- `RunAgain` goes through `again_after` (:4315) as a drop does; the replace's answer comes from its rerun; `Next::Bound` (:4231, :4297) is NotLanded (the drop landed, the replace did not).
- Busy answers that are NotLanded: from HOLD 1 (`with_unafs` answers Busy only after every attempt restarted, and with the section 3 rule an attempt restarts only when it issued no slot write); from `ticket_take` (:4178-4179, the op never ran); from `LOST_RUNS` exhaustion (:4303, every flip answered `Lost`, which writes no root slot); from HOLD 2 (:4258-4262 then `force_remount` :4261, with the section 3 rule only while no slot write was issued).

## 5. A non-Settled instance: discard it inside the same hold, on every mutating path

- After ANY call that can leave the instance non-Settled (every commit, flip, stage, every op under autocommit, every mount), read `fs.standing()` inside the SAME `MOUNT` hold.
- Not Settled: keep the call's own answer (section 2) and discard the instance in the hold: `request_mount_discard()` (:996), which `with_unafs_attempt` consumes before it releases the hold (:842-844).
- If the answer carried a doubt (`Replaced::Unknown`, `CommitFate::Unknown`): `fs.resolve_doubt(&doubt)` in the same hold, BEFORE the discard and before any remount (a new mount can commit at once: the reclaim drain). Landed / NotLanded from it is the answer; Unknown again: carry the `Doubt` out (it is `Clone`, RAM only) and resolve it before any remount through a device built the same way (`SdSectorDevice::open_on(handle)` :232, `BlockAdapter::for_partition(dev, &span)` :451, on a ciphered volume the cipher as `mount_with_key` :3611 installs it; a device without the cipher reads ciphertext and every resolve answers Unknown).
- Never resolve anything for an answer that carried no doubt: Landed is saved, NotLanded is not saved, a Result op's Err with standing Unknown is "may or may not".
- Never `force_remount` (:1015) after the hold for this: a reader on another core could be shown the instance between the two.
- What the kernel does today (base): `write_root` (fs/unafs.rs:3801-3806), the truncate shrink (fs/vfs.rs:1937), `set_attrs` (fs/vfs.rs:2088-2091), the ACL persist (`native_acl_write_on`, fs/unafs.rs:1136-1143) and `restore_version` (fs/unafs.rs:3910) call `request_mount_discard` on any Err.
- unlink (fs/vfs.rs:1943-1957), rename (:1968-1990), create and mkdir (:1852-1892), remove_dir (:2014-2032), remove_attr (:2035-2044), set_attr (:2049-2059), create_files_batch (:2102-2130), splitwrite's `Stage::Whole(Err)` (fs/unafs.rs:4234) and `Flip::Err` (:4288) do not.
- Liveness: a commit landed by read-back whose reload failed answers Ok with the instance Poisoned; no path discards it today, so every later change answers `MustRemount` until something remounts. S3 must discard on the standing, not on the Err.
- Reads on a non-Settled instance take the read view (the committed tree after a flush that answered Ok) or answer `MustRemount`, which fs/vfs.rs folds into `VfsError::NoSuchPath` (:1801-1802 and its siblings); S3 must split that fold so an I/O refusal never reads as "absent".

## 6. Every mutating kernel path S3 must change

Each path: read the answer as section 2 says; discard on a non-Settled standing in the hold (section 5); give the person the words of section 8.
- VFS `write` (fs/vfs.rs:1895-1908, through `diskfull::write_root` fs/unafs.rs:3801 and `write_or_full` :3778).
- VFS `truncate` (fs/vfs.rs:1911-1940: the zero-extend through `write_root`, the shrink through `truncate_data` :1937).
- VFS `unlink` (:1943-1957), `rename` (:1968-1990), `create` / `mkdir` (:1852-1892), `remove_dir` (:2014-2032).
- VFS `remove_attr` (:2035-2044), `set_attr` (:2049-2059), `set_attrs` (:2065-2095, autocommit off then one `commit`: replace with `commit_answer`), `create_files_batch` (:2102-2130).
- ACL rows: `native_acl_write_on` (fs/unafs.rs:1124-1146: autocommit off, one `commit`: replace with `commit_answer`).
- `restore_version` (fs/unafs.rs:3910).
- The split driver `splitwrite::run` (section 4) and the restart fence (section 3).
- The whole-file writers (BP-storage-11's `.new` + unlink + rename swap, BP-storage-13's users table) move onto `replace_data` / `replace_fresh` (SAFE-SAVE-PLAN S3).
- The shell verbs `snap create` (shell.rs:7727-7737) and `snap drop` (shell.rs:7742-7750): `snap drop` reports every Err as a failure, which is false after a drain-commit failure (x7); read it by the snapshot_drop rule of section 2.
- Every mount (`bind_in_hold` and the remount after a discard): read `standing()` after it.

## 7. The reviewer's work list, in order

1. The verb's or call's own answer is final (sections 2 and 4).
2. The restart fence on `slot_writes_issued` and Settled (section 3).
3. Discard in the same hold on every mutating path, with a resolve only of an answer's own doubt (sections 5 and 6).
4. Split `MustRemount` / I/O refusals from `NoSuchPath` in fs/vfs.rs (section 5).
5. The SD, card and tegra CMD24 / CMD25 timeout paths: wait DAT0 and CMD13, or latch the card failed; CMD13 on tegra; a busy bound of at least 500 ms (section 1).
6. Unknown is shown as "may or may not be saved" (section 8).
7. USB flush: SYNCHRONIZE CACHE (section 1).
8. The host `FileDevice` latch: done by SR10250 (section 1).
9. The stronger digest: done by SR10250 (SHA-256, section 2).

## 8. The words a person is shown

- Landed: saved.
- NotLanded: not saved; the old file is untouched (for a chunked write whose earlier chunks landed: not saved; the file holds its old contents and the part already written).
- Unknown, until its own doubt is resolved, and a Result op's Err with standing Unknown: the save may or may not have landed; never "your old file is untouched".
- A Busy that is NotLanded (section 4): not saved; try again.
