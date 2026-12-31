# Independent review of exec-busyjoin a58def87b: REVIEW: FAIL

Read-only review, nothing run. Compared with 7771df733. Line numbers are on a58def87b; re-measure each.
The read-side fixes mostly hold. The new replace paths introduce new ways to lose data, and accounts and one
security control now fail open. Defects ranked by harm to a person.

## D1. FAT: a failed replace can leave neither the old nor the new file
- vfs.rs `MountTable::put_file` with fat.rs `delete_located` and the FatBackend `unlink` (vfs.rs:1532).
- `delete_located` marks the directory entry deleted first, then frees the cluster chain. If freeing fails (now
  plausible: `write_sectors` passes Busy up), `unlink` returns an error though the file is already gone.
  `put_file` sees the error and deletes `<path>.new`, the only copy of the new bytes. The save core checks both
  names after a failed step; `put_file` never does.
- Ring 3 retries the identical TRUNC write, which recreates the file only if the busy clears within 1 s. Otherwise
  the file is gone and `save_whole` tells the app `Kept::Old`, which is false.
- Kernel callers have no retry (example: trash index via trash.rs `Mt::write_file`).

## D2. Any TRUNC write deletes the person's own file named `<path>.new`
- `put_file` calls `put_fresh(tmp)`, which unlinks an existing tmp. A person with `notes` and `notes.new` loses
  `notes.new` on any save of `notes`. Before the branch only `put_file_atomic` used `.new`.

## D3. The gap between unlink and rename in `put_file`
- `rename(tmp→path)` fails with a non-Unsupported error (busy is not retried for writes), or power is lost after
  `unlink(path)`: the target is absent, the new bytes exist only in `<path>.new`. Nothing in ring 3 adopts `.new`
  (`side_rule` checks only `.stage` and `.old`). Readers get ENOENT, "absent".
- Chain for Aether bookmarks: `bm_load` stays 0, the next toggle writes a one-entry file, the next replace runs
  `put_fresh(".new")` and deletes the stranded bookmarks. Same chain for Lumen conversations, Midden history, the
  Una and kernel trash indexes. The caller was told `Kept::Old`.

## D4. Accounts: an unreadable USERS.DAT boots to a desktop with no login (likely from code; not run)
- users.rs `service`, `try_load`. Io, BadChain or busy on USERS.DAT is never latched now. After
  `MOUNT_REFUSAL_BOUND` (4096 passes) `stage_no_store()` publishes the Desktop stage as "no-store" with no login
  screen. A bad sector or long busy means the machine boots past authentication.

## D5. Accounts on a native (UnaFS) root: a busy read at seat time shows "create first user"
- users.rs `seat_with`, `seat_on_root`. `seat_with` runs from the service loop, outside any `pausable` span, so
  the VFS never retries it; a busy comes back at once as `Leaf::Error`; the seat stays unknown. `seat_on_root`
  runs once and is never asked again except inside `flush`. The RAM table stays the one from the FAT copy (older
  by R99; empty on a machine set up on the native root). `stage_of_store` sees `user_count()==0` and shows the
  first-user form. Existing users cannot log in. A password change or new user made meanwhile is reported Ok,
  then dropped when a later `flush` seats, adopts the native table over the RAM rows and writes that. The native
  file itself is never overwritten.

## D6. Accounts wipe through an allocation refusal
- BUSYJOIN changed fat.rs `whole_err` to map `Refusal::NoMemory` to `FatError::Unsupported`. users.rs `try_load`
  treats Unsupported as "oversize": empty image, REFUSED, "store starts empty", `loaded=true`. First-user form.
  Creating a user flushes a one-row table over USERS.DAT. NoMemory should be a retryable error.

## D7. The side-file rule locks people out, and its instruction can destroy the only whole copy
- Leftovers arise from transient errors: after a successful swap `unlink(Old)` is best effort (app gets
  `Ok(Swapped)` but `.old` remains); after a successful FAT rewrite `unlink(Stage)` can fail; a failed stage write
  followed by a failed unlink leaves a partial `.stage` with the app told `Kept::Old`; power loss during the stage
  write leaves an intact target that is now locked.
- A person's own `X.old` or `X.stage` (`report.txt.old` is common) locks `X` in every app.
- What a person sees every start until the file is removed by hand (no UI offers it): Lumen "history: load failed
  (-17); this conversation is not being saved"; Aether bookmarks list empty, toggle flashes "bookmarks not saved …
  (-17)"; Aether history not recorded; Una editor open and save refused as "EEXIST (that name is taken)" (fs.rs:84,
  wrong text); Una trash index, Midden history, Holocron secrets, Diag patches refused.
- The wire line says "a person removes it". After a failed FAT rewrite the stage is the only whole copy and the
  target is cut, so removing it leaves the cut file readable as if whole.
- Safe automatic recovery is possible on UnaFS: `.old` present means the stage had passed its size check, so
  finish the swap; `.old` plus target: drop `.old`; `.stage` alone plus target: drop the stage. On FAT "partial
  stage, intact target" cannot be told from "whole stage, cut target": FAT needs a commit marker (a length and
  checksum header in the stage, or a marker file).

## D8. A security control now fails open
- rootacl.rs `store_file_refused`: an unreadable folder owner row now returns `None`, so the file is read and
  adopted. Before, it was refused. A planted, row-less machine-store file is adopted on a transient error.
  `get_attr` and `list_attrs` are never retried anywhere.

## D9. Sites the audit missed
- linuxabi sys.rs `stat_full`: `Err(_) => -ENOENT` (busy stat looks absent to Linux programs).
- linuxabi sys.rs `fstat` and sys3.rs `fd_meta` still use `fsize` and report `st_size=0` on busy.
- install/abimage.rs `read_kelf`, `read_rec`, `exists`, `Esp::get` use `.ok()?` / `is_ok()`: `kelf_put_row`
  rebuilds KELF.SHA from `None` and drops the other slot's row (that image boots "unverified"); `put` truncates
  then writes (a failure leaves the record cut).
- attrfacts.rs:215 and :390 `list_attrs().unwrap_or_default()`; jobs.rs:526 `body_of`; filetype.rs:462 sniff
  `unwrap_or_default` (a wrong type can be stamped).
- `put_fresh` on an absent target leaves a cut file when the write fails, while the app is told "still absent".
- vm.rs populate now raises SIGBUS on a transient busy: the process is killed, nothing corrupted.

## D10. aarch64 sleep under a lock (hazard, no site found), and a permit leak
- aarch64 hard-codes `holds=0`; its Mutex is a plain spin lock with no preempt-off. A lock held across a
  MountTable read inside `path_fulfil` would sleep holding it while SVC handlers spin with interrupts masked.
- If a task is killed while sleeping inside `pausable`, its permit slot (16 in total) is never freed.

## Other findings
- The read rule has one home. The REPLACE rule has five, with different failure handling: the core's
  `save_whole`; vfs `put_file` / `put_file_atomic` (`.new`); the users FAT `flush` (`USERS.NEW`);
  `sysleaf::publish`; prefs. `put_file` does not check both names after a failed step as the core does.
- The kernel stores read from the service loop get no retry at all (matters for D5).
- claim_run: FAT copy 1 can lag copy 0 on a persistent busy.
- trash `stat` still returns an Option; kernel lumen.rs `roots.pem` stat error still means NoTrustStore.
- In run r2, serial lines 1860 and 5780 show real busy answers on the side-file probes (`keys.html.old` /
  `.stage`) that the VFS did not retry.
- The save core's host tests miss failed-unlink-after-success and power-loss states as seen by readers.
- The UnaFS swap path rests on host tests only (QEMU ran only the FAT rewrite path). aarch64 and every app-side
  caller guard are compile-only. c5d757ba4 was not run on QEMU.
- Claim word "verified" at docs/dev/evidence/wave36-local/busyapps/design.md:248.
- LEDGER rows SR10235 to SR10237 sit at LEDGER.md:1438-1440; ledger-check.sh `tables()` stops at the blank line at
  :825 (already there on the base), so the gate reads none of them nor the other 608 rows below it.
- What held: wholefile_core read rule and retry_busy arithmetic PASS; kernel retry sleeps only with a permit, in a
  task, outside preempt-off, x86 with here_holds()==0; only idempotent ops retried; guarded files untouched; all
  eight captures complete and the quoted lines present; three whole checks 98/98 kernel cfg legs.
