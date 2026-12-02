# FOR S3 — what the kernel step must do with the UnaFS result contract

Rewritten whole by UNAFSCONTRACT2 (LEDGER SR10246) for SAFE-SAVE-PLAN step S3; it replaces the SR10245 version.
No kernel file was edited by SR10245 or SR10246 (the crate signatures the kernel calls are unchanged).
Kernel line numbers are read at d5c16dc43 in `unaos/crates/kernel/src/fs/unafs.rs` unless another file is named.
The crate API: `unafs::fs::{Replaced, Landing, Standing, Doubt, CommitError, CommitFate, CommitStats}`;
`UnaFS::{commit_answer, stage_answer, flip_answer, standing, doubt, resolve, commit_stats}`.
A host model of the split driver on this contract is `split_drive` in `unaos/libs/fs/unafs/tests/common/replace_harness.rs`.
The design: `contract2-design.md` here (MEASURE: PASS after four FAIL rounds).

## 1. The device contract the kernel must keep

Every answer the crate gives about the medium holds only for a `BlockDevice` that keeps four clauses (stated on the trait in `unaos/libs/fs/unafs/src/storage.rs` and on `Doubt`):
- W: a write that returns Ok is returned by later reads; it is durable after a flush that returns Ok.
- F: `flush` returns Ok only when every write issued before it that returned Ok is on the medium, and every write issued before it that returned an error is on the medium or will never reach it.
- E: a write that returns an error did not and will not reach the medium, or the device answers errors to every later flush, read and write until it is reset.
- R: a read returns the medium, or the device's own cache of writes that returned Ok; never other bytes.

What each kernel path must do:
- SD (`drivers/emmc2.rs` `write_block_512`): a DATA_DONE timeout (:843-845) and a programming-busy timeout (:857-859) return `BlockError::Io` after the data was pushed, while the card may still program the block.
- `SdSectorDevice::flush` (fs/unafs.rs:372-375) is a no-op for SD (only AHCI and NVMe issue a flush).
- So today SD breaks E and F on those two timeouts: a later flush answers Ok and the block can land after it.
- S3 must do one of: (a) on those timeouts, before returning the error, wait (bounded) until DAT0 releases and CMD13 reports the card out of the programming state; (b) make `flush` do that wait after any write error since the last flush, and answer an error when it cannot; (c) mark the card failed (every later command refused) on such a timeout, as AHCI and NVMe do.
- Until then a doubt on SD can answer NotLanded for a slot write that lands later, and a read view can be stale.
- AHCI (`drivers/ahci.rs` `issue_f`): a command timeout marks the port (`dongle::mark` :543) and stops it (`port_stop` :549); every later command on that port is refused, so the next flush fails and a doubt is Unknown (E and F kept).
- AHCI task-file error (:552-557): a completed command (the device reported its status); the sector may hold the old bytes, the new or garbage, never a later landing (E kept); the crate's resolve reads which.
- AHCI FLUSH CACHE EXT error (`flush_at` :1017, forwarded by `SdSectorDevice::flush` fs/unafs.rs:373): the cache may still hold writes; the crate answers Unknown for a slot write it covers.
- NVMe (`drivers/nvme.rs` `submit`): a timeout marks the controller dead (`DEAD` :241); every later command is refused, so the next flush fails (F kept for this boot).
- NVMe: the timed-out command is not aborted, so it can still land before power is lost; the next boot's resolve reads the medium as it is then.
- NVMe NVM Flush error (`flush` :720): Unknown for a slot write it covers.
- Read-ahead (clause R): a device that serves a read from a window filled before a write phase that went through another device breaks R; `ra_sync` (:4147-4153) is the existing rule; a resolve and a read view must not read through a stale window.

## 2. The answers (crate side, for reference)

- `Replaced::Landed`, `commit()` `Ok`, `commit_answer` `Ok`, `flip_answer` `Ok(Landed)`: the commit's tree is the active tree on the medium, durably — its slot write and a flush after it returned Ok, or a flush after the failed write returned Ok and the read-back holds the active record and every block of the commit's identity.
- `NotLanded` only for N1 (no root-slot write issued) and N2 (a failed slot write, then a flush that returned Ok, then the old record active).
- `Unknown { doubt }` / `CommitFate::Unknown(doubt)`: the instance is `Standing::Unknown`; `Doubt::resolve(device)` settles it when it can, and answers `Unknown` (never a wrong certainty) when run after other commits landed.
- `CommitFate::Refused`: the instance was not Settled when the call began; it wrote nothing and says nothing about what was staged before.
- On a non-Settled instance every public mutating entry point answers `MustRemount` before any I/O; every fallible read installs a read view (a flush, then the committed root reloaded) or answers `MustRemount`.
- `CommitStats::commits`: every landed commit, however settled. `CommitStats::slot_writes_issued`: every root-slot write, counted before it is called.
- The Result ops: `Ok` = every commit that carried the op's changes landed; `Err` with `standing()` Unknown and a cause that is not `MustRemount` = `doubt()` carried them; any other `Err` = none that carried them landed, and `commits` moved iff one that does not carry them landed (a version drop, the v6 -> v7 migration).
- `grow` and `fsck(true)` are multi-commit ops: `Err` with `commits` moved = a commit of theirs landed; a new mount and the op again finish it.

## 3. The restart fence (UNAFSTXN, `with_unafs_attempt` :792)

- Today: `commits_before` (:826), `durable = commits != commits_before` (:829); `busy && !durable` (:845-866) discards the mount (`*guard = None`) and returns `Attempt::Restart`, and `with_unafs` (:895) runs the closure again.
- SR10246 makes `commits` count read-back landings (the reviewer's r9: such a landed root was invisible to the fence), so the fence no longer restarts after any landed commit.
- It still restarts after a slot write whose fate is NotLanded (N2) or Unknown, which do not move `commits`: the Unknown instance (with its doubt) is discarded without a resolve and the closure re-runs, which can double-apply a non-idempotent op (a create that landed answers FileExists on the rerun) and loses the doubt.
- The rule S3 must implement: read `slot_writes_issued` beside `commits` at :826, and restart only when `slot_writes_issued` did not move across the closure AND `fs.standing()` is Settled.
- "Nothing was issued since I looked" is then a fact of the counter: no root slot was written by this instance in the window, so the medium's active root did not change in it (the ticket and MOUNT exclude any other writer).
- When `slot_writes_issued` moved: the closure's own answer stands (`Settled(Ok(r))`); if the instance is not Settled, section 5 applies inside the same hold.
- A Busy during the bind (`bind_in_hold` :806, `Attempt::Restart` :814): the mount's reclaim drain can commit; a restart re-mounts and re-drains, which drains nothing when the queue is empty; no user data rides that commit.

## 4. The two write paths

- Autocommit path: `with_unafs_write` (:4171) falls back to `with_unafs(f)` when there is no task id (:4172-4174) or the ticket is already this task's (:4175-4177).
- On aarch64 and on every non-`wc` x86 build `with_unafs_write` IS `with_unafs` (`pub use with_unafs as with_unafs_write`, :3996-3997): the autocommit path is the only path there.
- On the autocommit path the verb runs with autocommit on and its own answer is final: `Replaced::Landed` / `NotLanded` / `Unknown` exactly as the crate gave it; never re-derived from a later commit or a counter.
- Split path: `splitwrite::run` (:4191).
- HOLD 1 (:4195-4219): the op under `FreshHold` answers `Staged`, `RunAgain` or an error answer (`NotLanded`; never `Unknown`: the op commits nothing). An error answer is final: return it, stage nothing.
- The stage: replace `fs.commit()` at :4208 and :4211 and `fs.stage()` at :4212-4215 with `commit_answer()` / `stage_answer()`, and carry the `CommitError` out of the hold beside `r`.
- `Stage::Whole(Err(e))` (:4234) then maps: `CommitFate::NotLanded` -> `Replaced::NotLanded { cause, unwound: true }`; `Unknown(doubt)` -> `Replaced::Unknown { cause, doubt }` for the replace's own commit and `NotLanded` for a version drop's commit (a drop never carries the replace); `Refused` -> NotLanded about this call, and the instance is discarded (section 5).
- `Stage::Done` (:4222) with `r = Staged(_)` when `MOUNT_DISCARD` is set (the K9 discard, :4205): the staged replace goes with the mount; the answer is `NotLanded { unwound: true }`, never `Ok(r)`.
- HOLD 2 (:4245-4262): replace `fs.flip(&s)` and `fs.commit()` (:4248, :4252) with `flip_answer` / `commit_answer`.
- `Ok(Landed)` (a read-back landing included) -> the replace is `Landed(v)` with `v` from `Staged(v)`; `Ok(Restage)` -> the whole commit's answer; `Ok(Lost)` -> rerun as today; `Err` mapped as for the stage.
- `Flip::Err(e)` (:4288, "nothing landed") and `Some(Err(e))` (:4299) must stop treating every error as nothing landed.
- `RunAgain` goes through `again_after` (:4315) as a drop does; the replace's answer comes from its rerun; `Next::Bound` (:4231, :4297) is NotLanded (the drop landed, the replace did not).
- Busy answers that are NotLanded, and why:
- From HOLD 1 (the `?` closing the `with_unafs` opened at :4195): `with_unafs` answers Busy only after every attempt restarted, and an attempt restarts only when it issued no slot write (with the S3 rule of section 3; today when `commits` did not move); HOLD 1 under `FreshHold` commits only on the ciphered and unbound paths (:4208, :4211), and an issued slot write declines the restart; so nothing of the op is on the medium.
- From `ticket_take` (:4178-4179): the op never ran.
- From `LOST_RUNS` exhaustion (:4303): every run's flip answered `Lost`, which writes no root slot; drops that landed in earlier runs stay landed (versions only); the replace did not land.
- From HOLD 2 (:4258-4262, then `force_remount` :4261): with the S3 rule the hold restarted only while no slot write was issued, so the flip's slot write never ran; the staged RAM goes with the mount.

## 5. A non-Settled instance: resolve, then discard it inside the same hold

- After ANY call that can leave the instance non-Settled (every commit, flip, stage, and every op under autocommit), read `fs.standing()` inside the SAME `MOUNT` hold.
- `Unknown`: call `fs.resolve()` first, still in the hold.
- The instance's own device carries the partition span (`BlockAdapter::for_partition`, :451) and, on a ciphered volume, the volume cipher (installed by `mount_with_key`, :3611); a device without the cipher reads ciphertext and every resolve answers Unknown.
- `Landed` / `NotLanded` is the person's answer.
- `Unknown` again (the device is still failing): carry the `Doubt` out of the hold (it is `Clone`, RAM only) and resolve it BEFORE any remount, through a device built the same way (`SdSectorDevice::open_on(handle)` :232, `BlockAdapter::for_partition(dev, &span)` :451, the volume cipher installed).
- Before any remount, because a new mount can commit at once (`UnaFS::mount` runs the reclaim drain), and a resolve after another commit landed answers Unknown, never Landed.
- Then discard the instance in the hold: `request_mount_discard()` (:996), which `with_unafs_attempt` consumes before it releases the hold (:842-844), the idiom `native_acl_write_on` uses.
- Never `force_remount` (:1015) after the hold for this: a reader on another core could be shown the instance between the two.
- `Poisoned`: discard it in the hold the same way (no doubt to resolve).
- Until S3 lands the kernel never discards a non-Settled instance; its reads now take the read view (the committed tree) instead of the RAM of a transaction that did not land.
- When the read view cannot be installed a read answers `MustRemount`, which fs/vfs.rs folds into `VfsError::NoSuchPath` (:1801-1802 and its siblings fold every read error that way today, a pre-existing defect S3 should split so that an I/O refusal never reads as "absent").

## 6. Behaviour the kernel gets from the crate now (no kernel edit)

- `commit()` answers `Ok` for a commit whose slot write (or flush) errored and whose read-back settled it Landed (it answered `Err` before).
- `commit_stats().commits` counts those read-back landings; the restart fence declines a restart after one.
- Every public mutating entry point on a Poisoned or Unknown mount answers `MustRemount` (eight answered `NoSpace` and `reclaim_drain` answered Ok before); `diskfull::write_or_full` (:3778) maps only `NoSpace` to ENOSPC, so such a refusal is not counted as a full disk.
- Reads on such a mount answer the committed tree (the read view), or `MustRemount`.
- `UnaFS::last_commit` is gone (the kernel never called it).

## 7. The words a person is shown

- Landed: saved.
- NotLanded: not saved; the old file is untouched.
- Unknown, until resolved: the save may or may not have landed; never "your old file is untouched".
- A Busy that is NotLanded (section 4): not saved; try again.
