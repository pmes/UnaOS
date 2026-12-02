# FOR S3 — how the kernel's staged write driver must use the SR10245 contract

Written by UNAFSCONTRACT (LEDGER SR10245) for SAFE-SAVE-PLAN step S3.
No kernel file was edited by SR10245.
Line numbers are read at 5ff1c6ca3 in `unaos/crates/kernel/src/fs/unafs.rs` (`pub mod splitwrite`, :4000).
The crate API is `unafs::fs::{Replaced, Landing, Standing, Doubt}`, `UnaFS::{last_commit, standing, doubt, resolve}`.
A host model of the driver below is `split_drive` in `unaos/libs/fs/unafs/tests/common/replace_harness.rs`.

## What the driver does today, and why it is wrong for a replace

- `run` (:4191) keeps the op's own result `r` (:4195) and decides the commit's outcome from the commit calls alone.
- `Stage::Whole(Err(e))` (:4215 made, :4234 matched) returns `MountError::Fs(e)` and drops `r`.
- `Flip::Err(e)` (:4254 made, :4288 matched) returns `MountError::Fs(e)` with the comment "the flip failed and unwound: nothing landed", and drops `r`.
- `Flip::Restaged(res)` (:4252 made) and `Flip::Whole(res)` (:4248 made) carry `fs.commit()`'s `Result`; an `Err` there reaches `Some(Err(e)) => return Err(MountError::Fs(e))` (:4299) and drops `r`.
- `Stage::Whole(fs.commit())` is also made for a ciphered root (:4208) and for no bound span (:4211); its error is the same :4234 arm.
- Each of these treats an error as "nothing landed".
- Under SR10245 that is false in two cases: the slot write answered an error and the read-back holds the new root (`Landing::Landed`: the new tree is on the medium and the instance has reloaded it), and the slot write's fate cannot be read (`Landing::Unknown`).
- `Stage::Done` (:4205-4206, matched :4222) returns `Ok(r)` when `MOUNT_DISCARD` is set; for a replace `r` is `Replaced::Staged`, and the discard drops what was staged: that `Ok(r)` would tell a person the file was saved when it was not.

## The rules

1. The op closure returns the verb's `Replaced<T>` as `r`. Under `FreshHold` (:4198, autocommit off) a replace answers `Staged`, `RunAgain`, or an error answer (`NotLanded`, never `Unknown`: the op itself commits nothing). `Landed` from the op is impossible there.
2. An error answer from the op (`NotLanded { unwound }`) is final. Return it; do not stage. `unwound = true` means the instance discarded its whole open transaction.
3. `RunAgain` goes through `again_after` (:4315) as a drop today does. The replace's final answer comes from the rerun. If the bound is reached (`Next::Bound`, :4231 / :4297), the answer is `NotLanded`: the drop landed, the replace did not.
4. Read `fs.last_commit()` after EVERY failing `fs.commit()`, `fs.stage()` or `fs.flip()`, inside the SAME MOUNT hold, before any other commit, stage or flip on that instance (the value is per call and is reset by the next one). That means: inside the closure at :4208, :4211, :4212-4215 for `Stage::Whole`, and at :4248, :4250-4254 for `Flip`. Carry the `Landing` out of the hold beside the error, as the enums' payload: `Stage::Whole(Result<(), (FileSystemError, Landing)>)`, `Flip::Restaged(..)`, `Flip::Whole(..)`, `Flip::Err(FileSystemError, Landing)`.
5. Map each commit attempt that answered an error:
   - `Landing::Landed` = the op landed. Treat it exactly as `Flip::Ok` / `Stage::Whole(Ok(()))`: the replace is `Landed(v)` (with `v` from `Staged(v)`); a drop's commit leads to the rerun.
   - `Landing::NotLanded` = not landed. The replace is `NotLanded { cause, unwound: true }` (every failing commit unwinds).
   - `Landing::Unknown(doubt)` = the medium holds the old or the new tree. For the replace's own commit the answer is `Replaced::Unknown { cause, doubt }`. For a version drop's commit (`r` was `RunAgain`), the replace is `NotLanded` (a drop never carries it), and the instance still refuses changes (rule 7).
6. `Stage::Done` with `r = Staged(_)` (the K9 discard, :4205) is `NotLanded { unwound: true }`, never `Ok(r)`.
7. After ANY error answer, read `fs.standing()` in the same hold. `Poisoned` or `Unknown` means: every change on that instance now answers `FileSystemError::MustRemount`, and its reads answer from RAM, which may be the transaction in doubt. Drop the bound instance (`force_remount`, :1015) before any further read or write of the volume.
8. Resolve an `Unknown` BEFORE the remount, through a fresh device on the same medium: `doubt.resolve(&mut device)` with the device `write_phase` opens (`SdSectorDevice::open_on(handle)`, :4339). A mount can commit at once (`UnaFS::mount` runs the reclaim drain, a commit, when the queue is not empty), and `Doubt::resolve` is exact only while no other commit has landed since the doubt. `Landed` / `NotLanded` is then the person's answer; `Unknown` again means the medium cannot be read yet: say so, and do not mount for writing until it reads.
9. A `MountError::Busy` from the flip's hold (:4258-4262) is `NotLanded`: `force_remount` drops the staged RAM; no slot write was issued.
10. The person-facing words follow the answer: `Landed` = saved; `NotLanded` = not saved, the old file is untouched; `Unknown` (until resolved) = the save may or may not have landed; never "your old file is untouched" for `Unknown`.

## Behaviour the kernel already gets from the crate (no kernel edit)

- A mount whose unwind could not reload now answers `MustRemount` to every change, where it answered `NoSpace` before.
  `diskfull::write_or_full` (:3778) maps only `NoSpace` to ENOSPC, so such a write is no longer counted as a full disk; it reaches the generic backend error.
- A failed `write_data` / `truncate_data` whose unwind reloads no longer leaves the ROCOMPAT `versions` bit in RAM.
- A refcount-map leaf read fault inside a write's `nospace_room` is an I/O error and drops no version.
- `flip` refuses (`MustRemount`) on a Poisoned or Unknown instance.
