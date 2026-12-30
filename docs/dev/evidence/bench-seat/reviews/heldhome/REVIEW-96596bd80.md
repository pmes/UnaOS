REVIEW: PASS WITH CONDITIONS

exec-heldhome 2b9e9d6f6..96596bd80 (last code f0d9c5716). Read by sha only; nothing built or run by the reviewer. Lane results
quoted in the branch's docs are the builder's. K = unaos/crates/kernel/src.

## Conditions (all small)

1. The record can state something untrue (K/fs/heldhome.rs:316-319, line written from `kept_apply_ref`).
   a. A FAT move that fails and cannot be recovered at once returns `Unfinished` (:967-968). The log then says "The entry above
      did not finish." `move_recover` can complete that same move at the next start (:1036-1049) and adds no line. The record
      then says a gift did not happen when it did. Cure: for `Unfinished` write "The entry above is finished or undone at the
      next start.", and have `move_recover` add its result.
   b. `RECORDED` is read and cleared outside `Turn`. A second restore refused as `Running` (:332), or as `NotAdmin`, between
      the first one's record and its end takes the flag and writes "did not finish" under the running one. Cure: move the flag
      and the line inside `apply`, while `Turn` is held.
2. docs/SECURITY.md calls HOMES.LOG "kernel-only ... kept for administrators". The doors that ask as the person do refuse it.
   The shell acts as the kernel (K/shell.rs:430), and `cat` and `rm` (:610-613; `vfs_write_open` :478 asks only whether the
   volume is writable) have no role check, so anyone at the shell can read or delete it. The QUARRYPRINCIPAL row names the
   shell's reads and Quarry's changes, not the shell's writes. Say it in both places.
3. `unmake` deletes by name, not by uid (:386-391). When `still` fails because that name now has another uid (:300), it
   deletes that other account. It needs a delete and a re-create of the same name within moments, so it is unlikely, but the
   check is one line: go on only when `id_of(name) == Some(to.uid)`; best asked under the accounts lock.
4. WALKCOST names only the service pass. Quarry's walk runs in the key handler, once per key typed, with MODEL held
   (K/video/quarry/toolbar.rs:371-404, `run_search` :333), up to 512 folders (:37), and asks by path for each folder and hit
   (:297). Add that to the row.

## Is the launcher frozen by the walk?

It is not per keystroke, but it is not in the background either. `launcher::service` (K/video/launcher.rs:995-1003) walks once
per open, and again when the person changed, inside the desktop's service pass (settings.rs:483). Until it returns, that pass
draws no results and does no other furniture work. That was so before, at 2.8-4.0 s; now 6.8-11.9 s. Only on a native root
whose name index is not ready. The figures are from a loaded QEMU. Acceptable to land with the row; the better cure is no
native walk while the index builds. Quarry's walk is on the key path (condition 4).

## Earlier conditions

1 SECURITY.md names the kernel's own readers and QUARRYPRINCIPAL: met.
2 search filtered: met. `snapshot_from` lists with `read_dir_as` (K/fs/search.rs:81; K/fs/vfs.rs:4648), Quarry asks `visible`
  (toolbar.rs:297).
3 New Account: met. Undone, or AccountOnly when the account cannot be removed.
4 held trees: met, sealed at the hold and at each boot (K/fs/pathauth.rs:742, :761; only on a native root, :257).
5 dots refused in the core, and `foreign_home_read` knows "doubt" (vfs.rs:4270): met.
6 readable native home sealed at delete, put back if the delete fails (K/fs/users.rs:4968 on): met. It runs under the accounts
  lock; no second take of that lock was found (`store_id` is an atomic, :4508).
7 FAT settings set aside after the account exists, and put back: met.
8 Trash: met. `acting` answers busy when the person is not the one who began.

## Read hardest

- Cached results: `FILES` carries `FILES_FOR`; a mismatch clears and walks again (launcher.rs:950, :1001-1007). The person is
  read before the walk, so a change during it is caught at the next rank. The rows go through `open_read` again as the current
  person (K/video/filesearch.rs:514-517). Closing clears both; Quarry's list is freed when its window closes at logout.
- Counts: hits are counted after the filter in both walks, and the launcher and Quarry show filtered numbers. The unfiltered
  `cand=` goes to serial only. Recents belong to one home (filesearch.rs:481-485) and pass the same filter.
- Name index on a native root: filtered by asker at both callers (search.rs `query`; filesearch.rs:517). One gap that is not a
  leak: candidates are cut to 64 and 20 (filesearch.rs:38, :42) before the filter, so hidden names can push out a person's own.
- `unmake`: `create_row` refuses an existing name (users.rs:779), so a failure before the account is made removes nothing. The
  uid is not reissued: `next_uid` goes back only when the create itself did not reach the store (:823). Native: a failed last
  write lands nothing. FAT: a rename that answered with an error but landed is looked for and accepted.
- HOMES.LOG: owner row `kernel` before any byte on a native root (K/fs/sysleaf.rs `write`); under HCRON on a FAT. The trim drops
  the older half and then adds the new line, so the newest is kept. Both rewrites remove the old file before the new one is in
  place (`publish`; `fat_write_in` users.rs:4316), so a power cut there can lose the history. Worth a queue row.

## Sentences

Plain and true: "Nothing was moved and no account was made. Try again."; "The account was made without the files. Use Give for
them."; "Nothing has been given back yet."; the five entry lines. Not always true: "The entry above did not finish."
(condition 1). A record that cannot be written says "The disk is busy. Try again.", which hides the reason; may be queued.

## Fit to land

Yes, after 1-4. 2 and 4 are text; 1 and 3 are a few lines each in heldhome.rs.
Not looked at: the witness beyond its search, new-fail and log legs; the open PATHAUTH lnx-logout failure on one native lane
(LEDGER SR10305 says its cause was not found).
