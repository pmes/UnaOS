# FOR S3 — what the kernel step must do with the UnaFS result contract

Rewritten whole by UNAFSCONTRACT3 (LEDGER SR10250) after the third independent S2 review; it replaces the SR10246 version.
Corrected by UNAFSCONTRACT4 (LEDGER SR10258) after the fourth review (origin/exec-rmbp-sheets
docs/dev/evidence/wave36-seat/unafsreview4/REVIEW.md): the lines it found false or unprovable (15, 20, 47, 54-60, 72, 79,
130, 167 of the SR10250 text) now say only what the code and the tests show; section 9 answers S3-KERNEL-REPLACE.md
section 9. Design and measure: docs/dev/evidence/wave36-local/unafscontract4/design.md (MEASURE: PASS after two FAIL rounds).
The crate API: `unafs::fs::{Replaced, Landing, Standing, Doubt, CommitError, CommitFate, CommitStats, OpAgain}`;
`UnaFS::{commit_answer, stage_answer, flip_answer, standing, resolve_doubt, commit_stats, superblock, device, into_device, read_block_raw}`;
`unafs::storage::Latch`, `unafs::FileDevice`.
`UnaFS::doubt()` and `UnaFS::resolve()` are removed (section 2); the fields `UnaFS::device` and `UnaFS::superblock` are crate-private.
The only kernel lines this arc edited are the D6 field accessors (listed in NOTES.md, UNAFSCONTRACT3 section); every one is line-neutral.
Kernel line numbers are read at ab81964f8 in `unaos/crates/kernel/src/fs/unafs.rs` unless another file is named.
A host model of the split driver on this contract is `split_drive` in `unaos/libs/fs/unafs/tests/common/replace_harness.rs`.
The design: `contract3-design.md` here (MEASURE: PASS after two FAIL rounds).

## 1. The device contract, and what each machine's driver does today

The contract (stated on `BlockDevice` in `unaos/libs/fs/unafs/src/storage.rs` and on `Doubt`); every answer about the medium holds only under W, F, R, and — for a power cut, which returns no error — under S (below):
- W: a write that returned Ok is what later reads of that block return until it is written again; it is durable (survives a power cut) only after a flush that returned Ok.
- F: `flush` returns Ok only when every write issued before it is settled on the medium: each write that returned Ok is on the medium, and each write that returned an error is on the medium in some form (whole, torn, other bytes) or will never reach it.
- R: a read returns the bytes on the medium, or the bytes of a write that returned Ok and is not yet flushed; an error is an error, never other bytes.
- SR10246's clause E ("a write that errors did not and will not land, or the device fails every later call") is dropped: every answer is decided after a flush that returned Ok, so F carries what E carried, and E forbade a harmless case (a write that errored after reaching the medium with the device still up, the AHCI read-back mismatch below), which the crate answers correctly.
- A write that returned an error may leave anything over the bytes it covers (F's "in some form": old, new, zeros, a torn mix). No answer assumes otherwise (UNAFSCONTRACT4): after a failed root-slot write or block-0 rewrite the crate flushes and reads the block back; if it holds neither the old nor the new bytes it puts the old bytes back once (write, flush, read back); when it cannot show either it answers with cause `FileSystemError::VolumeAtRisk` (the doubt answers `at_risk()`), never Landed and never a plain NotLanded. A failed write of any other block leaves a block no committed root reaches.
- What the tests show: `tests/fault_kinds.rs` (UNAFSCONTRACT4) at every write index of replace_data, replace_data keeping a version, replace_fresh, a split replace_data, create + write + `commit_answer`, on v7, v6 (the migration) and a full versioned volume (the drop commit), with the write answering Err and leaving the old bytes, the new bytes, zeros, two torn mixes, or the old bytes with the active slot's sector zeroed, then the device healthy / every flush failing / the next read failing / the next write failing, plus a read error at every read index, on four shapes (write-through and write-back, single-sector and read-modify-write slot write): the run count and the result are in docs/dev/evidence/wave36-local/unafscontract4/. The earlier suite's `Mode::Torn` keeps sector 0 new (`block[512..].fill(0xE7)`) and never put other bytes over the active slot or block 0; it did not show this (the fourth review).
- S, what no call can detect: a POWER CUT during a write that leaves other bytes in a sector. Crash consistency (a remount finds the old tree or the new) assumes each 512 B sector a write covers lands whole (old or new) or not at all. Sites that depend on it: the root block — one sector with the kernel adapter's single-sector write, the whole block (both slots) on a device whose slot write is the trait default's read-modify-write — and block 0 (one superblock, no backup in the format; rewritten only by the v6 -> v7 migration, grow and the key slots). What a driver must give: a true single-sector root write and a sector that lands whole or not at all at a cut.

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
  - The timed-out command is not aborted and can still complete before power is lost. A `Doubt` is RAM only: no doubt survives a reboot, and the next boot mounts whatever the medium then holds; nothing answers for the earlier save after it.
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
- Every driver above whose timed-out or failed write can still land later (Pi emmc2, rMBP card, Orin): a timed-out write of a TREE block (not the slot) answers NotLanded (true) with the instance Settled; the next save reuses the block (it is free in the committed tree) and answers Landed; the late write then lands over it and the file holds neither contents (the fourth review's weak-device table, `r4_outside_contract_weak_devices`, small/data/auto ErrLate).

What each kernel path must do (S3; driver work needs metal):
- emmc2 and sdhc CMD24 / CMD25 timeout and error paths: before returning the error, wait (bounded, at least 500 ms) until DAT0 releases and CMD13 reports the card out of `prg`; or make `flush` do that wait after any write error since the last flush and answer an error when it cannot; or mark the card failed (every later command refused) as AHCI and NVMe do.
- tegra: add CMD13 after CMD24 (error mask and CURRENT_STATE), raise the DAT0 bound to at least 500 ms, and apply the emmc2 rule to its timeouts.
- USB: issue SYNCHRONIZE CACHE (10) in `flush` for the Usb and Global-USB handles, and apply the same rule to a failed or timed-out WRITE(10).
- Read-ahead (clause R): `ra_sync` (:4147-4153) is the rule on the split path; a resolve and a read view must not read through a window filled before a write that went through another device.

The host `FileDevice` (crate side, done here): the first write or flush error latches the file for the rest of the process (`Latch` plus a process registry keyed by (st_dev, st_ino)); every call of every value on that file then fails. A new process opening a file after a write error is outside the contract (Linux reports a writeback error only to a descriptor open at the time).

## 2. The answers, and whose doubt it is

- The rule: the verb's or call's own answer is final; resolve only a doubt that the answer itself carried; `standing()` decides only whether the instance may be used again (Settled: yes; Poisoned or Unknown: discard it).
- Settled is usable (UNAFSCONTRACT4): a refcount-map read error belongs to the call that met it — that call answers `Storage(Io)` (never NoSpace) and, when nothing was staged before it, its transaction is unwound so the next call reads the leaf again; inside a caller's open transaction the fault stays until that transaction's commit refuses (NotLanded) and unwinds. Shown by `r4_settled_instance_refuses_after_one_read_fault`, `one_read_fault_is_one_call`, `open_transaction_keeps_its_work_and_its_fault`. Before, one read error left a Settled instance refusing every replace and `create_file` answering NoSpace.
- After a Result op's `Err` inside a caller's open transaction, `has_staged()` false = the op discarded the caller's whole transaction (an op that staged something and failed unwinds, as before this arc); a `commit_answer` Ok after that landed an empty transaction.
- A `Doubt` reaches a caller only inside the answer of the call that issued the commit: `Replaced::Unknown { doubt }`, `CommitError { fate: CommitFate::Unknown(doubt) }` (and `Landing::Unknown`, the same doubt handed back by its resolve).
- `UnaFS::doubt()` / `UnaFS::resolve()` are gone: the instance's pending doubt could be the v6 -> v7 migration's second commit (after the save answered Landed), a version drop's commit (before the save answered NotLanded), or `snapshot_drop`'s drain commit (after the drop landed); resolving it would report another commit's fate as the save's (the review's x8; tests/replace_review3.rs x8 holds all four shapes).
- `UnaFS::resolve_doubt(&doubt)` resolves an answer's own doubt through the instance's device (partition span and cipher included); it takes the doubt as an argument and settles that commit only.
- `Replaced::Landed`, `commit()` Ok, `commit_answer` Ok, `flip_answer` `Ok(Landed)`: the commit's tree is the active tree on the medium, durably — its slot write and a flush after it returned Ok, or a flush after the failed write returned Ok and the read-back holds the active record and every block of the commit's identity.
- `NotLanded` only for N1 (no root-slot write issued) and N2 (a failed slot write, a flush that returned Ok, the old record active).
- `Unknown { doubt }` / `CommitFate::Unknown(doubt)`: this call's slot write is in doubt; a resolve of THAT doubt settles it when it can.
- A resolve is bound to the medium the commit wrote (UNAFSCONTRACT4): block 0 must be the block 0 the instance knew (SHA-256), and NotLanded needs the commit's own blocks to read back with their digests (they passed the barrier flush before the slot write: on that medium they hold the commit's bytes, on an older copy they do not); Landed needs the same. Otherwise `Unknown` with `why()`: `OtherVolume`, `Behind` (generation older than the doubt's old root), `NoRoot`, `Superblock`, `Read`, `Flush`, `Neither`, `NoIdentity`.
- Under the device contract, with nothing writing the volume outside the crate's commits, on that medium, a resolve answers Unknown or the truth about the BYTES (a false Landed would need a SHA-256 collision). A late Landed is a fact about the bytes, not about the first commit: a commit that never landed, then the same bytes saved again with the same clock stamp, resolves Landed (`r4_late_resolve_after_the_same_bytes_are_saved_again`). Never read a late Landed as "the first save survived".
- Residue: the format has no volume identity (the superblock holds magic, version, geometry and two inode ids: superblock.rs:160-173; two unkeyed volumes of one size have byte-identical block 0). A copy holding the commit's blocks byte for byte (taken after the barrier, a mirror half) cannot be told from the medium: NotLanded through it is true of the copy only.
- A doubt of the v6 -> v7 migration's flag-clear commit carries the first commit (`carries_landed()`): it answers only Landed or Unknown, never NotLanded (the first commit already carried the save).
- `CommitFate::Refused`: the instance was not Settled when the call began; it wrote nothing and says nothing about what was staged before.
- `Landed` can come with the instance Poisoned (the reload after a read-back landing failed) or Unknown (the migration's second commit); `NotLanded` with the instance Unknown (a version drop's commit in doubt, cause `DropInDoubt(doubt)` or `DropVolumeAtRisk(doubt)`). The answer stands; the standing only decides that the instance must be discarded.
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
- If the answer carried a doubt (`Replaced::Unknown`, `CommitFate::Unknown`): `fs.resolve_doubt(&doubt)` in the same hold, BEFORE the discard and before any remount (a new mount can commit at once: the reclaim drain). Landed / NotLanded from it is the answer; Unknown again: a second resolve through a device built the same way (`SdSectorDevice::open_on(handle)` :232, `BlockAdapter::for_partition(dev, &span)` :451, on a ciphered volume with the cipher as `mount_with_key` :3611 installs it; without it the root block reads as no record and the answer is Unknown). Nothing in the kernel checks that the handle still names the same disk (fs/unafs.rs:227-231); the crate's binding (section 2) makes a resolve through another disk answer Unknown (`OtherVolume`, `Behind`), never Landed or NotLanded, except through a byte copy of the commit's blocks (it answers NotLanded, true of the copy only: section 2's residue; `r5_doubt_volume_binding`, device E) and a same-size blank unkeyed volume (`Behind`, Unknown). UNAFSCONTRACT5 (SR10261): this holds for EVERY answer that carries a doubt, including a doubt with `at_risk()` that is not `damaged()` (UNCHECKED: no look could be made; a resolve settles it once the device answers) and the version-drop doubt of `NotLanded { cause: DropInDoubt(doubt) | DropVolumeAtRisk(doubt) }` (its Landed = the drop landed and the listed versions are gone; NotLanded = versions kept). Resolve ONLY inside the hold, and only through the device this instance mounted or one the hold just built the same way: two volumes that received the identical save at the same clock stamp are byte-identical in every block a doubt binds (the format has no volume identity), so a resolve through a SIBLING volume with that identical save answers Landed for it (the review-5 residue, documented, not closed).
- UNAFSCONTRACT5 (SR10261), CORRECTED: an answer with cause `VolumeAtRisk` carries a doubt with `at_risk()` (or, for a migration, the at-risk doubt is held by the instance and the standing is Unknown). `damaged()` = the crate read the block after its own put-back and saw it not whole (no superblock, no valid root, or an older root active): no resolve settles it (a resolve writes nothing); the volume needs repair before it mounts, or (`Behind`) it mounts an older tree. NOT `damaged()` (UNCHECKED: the device answered no look): resolve as above; the answer settles when the device answers, or the resolve finds the block damaged. A failed root-slot write whose look then read the volume whole (WHOLE) is NOT at risk: plain Unknown, cause the I/O error, resolved as any Unknown. No "repair" words on an answer a resolve can still settle (section 8).
- REVIEW 6 K1, THE BOUND: at most two resolves per doubt, both inside the hold: one through the mounted device, one through a device just built. No wait and no loop in the hold. Still Unknown: the section 8 words, discard the instance; the doubt ends with it (nothing resolves it later); the next mount is the look, and what it finds is not an answer about this save.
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

## 6b. A permit (UNAFSPERMIT, SR10262; review of 1272959a1)

- A `RoomPermit` has no volume identity: its (inode, seq) pairs repeat from volume to volume. Build the list and spend it on the SAME mount. Drop every open list (an open "make room" dialog) at any remount, any discard of the instance (section 5) and any `fsck` repair, and build it again.
- The removal and the save are TWO commits. A power cut between them: the listed versions are gone, the save is not made, the file holds its old contents. In the split driver the MOUNT is released between the two flips, so another writer can take the room: the save then answers NoSpace with the versions already gone. Say what was removed (`last_permitted`) in both cases.
- Size a list for `replace_fresh` with `replace_fresh_room`, not with the data plus `ROOM_MARGIN_REPLACE_FRESH`.
- `permit_frees` is an estimate, not a promise, on a volume with snapshots.

## 6c. A file renamed over another (UNLINKRING-SAVE, SR10262)

- `UnaFS::rename_over(parent, old_name, new_parent, new_name, keep_version, rows) -> Replaced<u64>`: one transaction; the moved file inherits the replaced one's version ring, and with `keep_version` its contents as the newest version. Read the answer as `replace_fresh`'s (section 2). `rename_over_room` (the same names and `rows`) is its charge: size a permit's list with it.
- A power cut leaves both names as they were, or the new file with the whole history and no `old_name`. `unlink` + `rename` has neither property: never write a swap that way on UnaFS.
- The replaced file's attributes go with its inode. The caller passes the access rows in `rows` (`Some` sets, `None` removes) and they land with the swap, never before it. The rule the kernel keeps (`NativeBackend::rename_over`): when the replaced file has an owner, the name keeps its `owner` and `grants:` rows exactly, every other `grants:` row of the moved file is removed, whoever owned the moved file; and the person asking must be able to read the replaced file. An inherited history must not become more public than the file it came from.
- `keep_version = false` is for a store that must not grow a history (`MountTable::put_store_atomic` lists them) and for generated output. It still carries a ring the file already has.
- Merging two rings can remove up to 9 versions at once (counted in `versions_dropped`): QUEUE UNAFSPERMIT-RINGCAP.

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
- NotLanded: not saved; your current file is untouched (for a chunked write whose earlier chunks landed: the old contents and the part already written). UNAFSPERMIT (SR10262, R141): without a permit nothing is removed for room: a full volume answers NotLanded with cause `NoSpace` ("volume full"), every kept version still there; S3's callers (keep_version = false, system stores) never hold a permit. A saver that holds one (`with_room_permit`, the versions a person said yes to) reads P = `CommitStats::versions_permitted` after the call minus before it and `last_permitted()` (which ones): P > 0 adds "the N kept versions you chose were removed to make room" — on NotLanded too (the drop landed before the save; `bench5_notlanded_after_a_permitted_drop_tells_the_count`). `versions_dropped` moves only by the ring cap (a file's own oldest version when a ninth is kept): "its oldest kept version was replaced by this one". Landed after a removal: "saved" and the same clause.
- NotLanded with cause `DropInDoubt(doubt)`: not saved; your current file is untouched; a version drop made to free room may or may not have removed the listed versions (resolve the doubt to say which). REVIEW 6 K3: when the count already moved (N > 0) the doubt in `Drop…(doubt)` is the migration's, not the drop's (on a v6 volume the drop rides the migration's FIRST commit, which landed and is counted; what is in doubt is the block-0 rewrite or the flag-clear commit after it): say N removed, and say nothing more about versions whatever the doubt resolves. With cause `DropVolumeAtRisk(doubt)` or `VolumeAtRisk`: not saved, and the volume may not open; with `damaged()` it needs repair before it opens; without, say so only after a resolve inside the hold still answers Unknown. Never "trying again is safe".
- Unknown with an `at_risk()` doubt (cause `VolumeAtRisk`): resolve first (section 5). Still Unknown and `damaged()`: the save may or may not be on the medium, and the volume needs repair before it opens. Still Unknown and not `damaged()`: the save may or may not be on the medium; the device did not answer.
- REVIEW 6 K2: cause `VolumeAtRisk` with NO doubt in the answer (`Err(VolumeAtRisk)` from a Result op under autocommit, `grow`, `set_key_slot`; `Replaced::NotLanded { cause: VolumeAtRisk }` of the v6 migration's block-0 rewrite): there is nothing to resolve, and the caller cannot read `damaged()` (the instance holds that doubt privately). Result op: may or may not have been done, and the volume may not open. NotLanded: not saved, and the volume may not open. Discard the instance in the hold; the next mount is the look.
- Unknown, until its own doubt is resolved, and a Result op's Err with standing Unknown: the save may or may not have landed; never "your old file is untouched".
- A Busy that is NotLanded (section 4): not saved; try again.

## 9. Answers to S3-KERNEL-REPLACE.md section 9

Read at origin/exec-rmbp-sheets `docs/dev/evidence/wave36-seat/S3-KERNEL-REPLACE.md` section 9; each difference judged
from the crate's code at this branch's tip (nothing here ran in a kernel or on hardware).
1. One entry (`MountTable::replace`) choosing the verb, against "the writers move onto `replace_data` / `replace_fresh`":
   no conflict in the code. Both verbs are the crate's (fs.rs `replace_data`, `replace_fresh`); the crate does not
   constrain how the kernel routes callers to them. The sheet is right; FOR-S3 §6 is satisfied by it.
2. `standing()` read once in `with_unafs_attempt` after the closure, against per path: the standing is per instance and
   readable after any call; one read after the closure inside the same `MOUNT` hold sees what every per-path read would
   see, provided no path releases the hold between its call and that read and the resolve of an answer's doubt runs
   before the discard. The sheet is right (same rule, one site).
3. Resolve inside the hold, no `Doubt` handed to callers, against carrying it out: `Doubt` is `Clone` and RAM only;
   resolving in the hold is valid, and with UNAFSCONTRACT4 a second resolve through a fresh device is bound to the
   medium (block 0 and the commit's identity), so a handle that names another disk answers Unknown, not a certainty.
   The sheet is right. UNAFSCONTRACT5 (SR10261), CORRECTED: the crate facts it must add are: a doubt with `damaged()` is
   not settled by any resolve (the medium needs repair); an `at_risk()` doubt that is not `damaged()` IS resolved in the hold
   (it settles once the device answers); the drop doubt of `DropInDoubt` / `DropVolumeAtRisk` is resolved the same way; a
   doubt with `carries_landed()` never resolves NotLanded; and the resolve must use only the mounted device or one the hold
   just built (a sibling volume with the identical save answers Landed: section 5).
4. Driver fixes out of S3, `Unsure(Unsettled)` on a medium whose driver does not settle a failed write: the crate's N2
   NotLanded (fs.rs `txn_unwind`: a flush that returned Ok, then the old root read back with the commit's blocks) is true
   only under clause F, which those drivers break (section 1). The sheet is right. It must also map the new cause:
   `NotLanded { cause: VolumeAtRisk }` is neither `Kept` ("the old file is untouched; trying again is safe" is false
   when the volume may not mount) nor `Replaced`; and `Unknown { cause: VolumeAtRisk }` is not `Unsure`'s "each
   complete": both need an outcome that says the volume may need repair.
5. Splitting `MustRemount` / I/O from `NoSuchPath` in `fs/vfs.rs` after `exec-pathauth`: kernel code only; the crate
   returns them as distinct `FileSystemError` values (and, from UNAFSCONTRACT4, never `NoSpace` for a read error). No
   crate-side objection.
6. FAT: the crate is UnaFS only; nothing in it decides this.
7. Ring 3 (`SYS_PATH_WRITE`): outside the crate.
8. BP-storage-21 (`NoSpace` through diskfull's one note): consistent with the crate — from UNAFSCONTRACT4 a refcount-map
   read error answers `Storage(Io)`, so `NoSpace` reaches the note only for a full volume (or the metadata reserve).
9. S1 as a prerequisite: kernel-side (the read error folded into "absent" is in `fs/vfs.rs`); the crate distinguishes the
   errors. No crate-side objection.
10. Kept as FOR-S3 says: the fence (§3) and the split mapping (§4) stand; the words (§8) changed in UNAFSCONTRACT4
    (NotLanded may come with dropped versions; `VolumeAtRisk` has its own words), so the sheet's copy of the words must
    take section 8 as it now stands.
