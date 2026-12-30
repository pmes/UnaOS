REVIEW: PASS WITH CONDITIONS

exec-unafsreplace, 1272959a1..367ce0585 (merge c8e83b6d6 skipped). Read by sha. Nothing was built or run by me: findings are
reasoned from the code, run results are the builder's (RUNS.md).
Crate = unaos/libs/fs/unafs/src/, kernel = unaos/crates/kernel/src/. Line numbers at 367ce0585.

Is a78c4bda6 fit as the FINAL crate API? NOT YET. Two changes to `rename_over` first (N1, N2). Everything else in it is fit.

## Conditions before landing

N3. Linux programs must stop making versions (question d).
    - O_TRUNC (linuxabi/sys.rs:215) goes through `truncate`, which keeps the old contents. Before, it unlinked. So each rewritten
      output now keeps up to 8 full old copies. Nothing bounds the total: the 10 % figure is only reported. A self-hosted build
      fills the volume, and no person is there to give a permit. This is new in 3771e628a.
    - It also harms a person's history. The crate makes one version per overwriting write call (fs.rs:3241-3245), and the Linux
      write path calls it once per 4096 bytes (sys.rs:374-376); msync does so per dirty page (vm.rs:540). Rewriting 32 KiB in
      place makes 8 versions of half-written states and pushes out every older one. That part is older than this round.
    THE RULE I WOULD SHIP: history is made by a person's save, not by a program's write. A Linux program's write never makes a
    version of a file that has none. If the file already has versions (a person has saved over it), the program adds at most ONE
    per open-for-write, taken at O_TRUNC, at the first overwrite, or at a rename over it. It never releases a ring.
    HOOK: the Linux layer only. do_open's O_TRUNC (sys.rs:215), write_desc (:376), set_len (sys3.rs:224, :231), the mapped-file
    write-back (vm.rs:540), do_rename (:745, which passes `true` always). They need one VFS form that carries `keep`; inside the
    MOUNT hold the native backend turns set_versioning off for that call, or uses replace_data(id, &[], keep) for O_TRUNC. The
    person's verbs (save_file, put_file_atomic, `mv -f`, `cp -f`) stay as they are.
    Cost, stated: the first Linux edit of a document a person saved only once keeps no copy of it.
    Also: StreamOut::finish (fs/vfs.rs, `swap_in(.., true)`) keeps up to 8 old renders and shot masks. Give it `keep` too; the
    export and the mask pass false, `cp -f` passes true.

N4. The privacy rule covers only a new file that has NO owner (question b). fs/vfs.rs:2035-2059.
    - A moved file with its own owner keeps its own rows, and inherits the replaced file's history. Example: Alice's document
      grants Bob read and write. Bob's file grants Carol read. `rename_over` Bob's onto Alice's: Carol can now read Alice's old
      contents, Bob owns them and may grant them to anyone, and Alice may be locked out of her own history.
    - So yes: replacing a file can be used to take ownership of another person's history. It needs read and write on that file,
      so Bob gains no contents he could not copy; he gains the ownership, and other people gain the reading.
    - A moved file with no owner but with stray `grants:` rows keeps those rows beside the inherited owner. They start to count.
    - The rustdoc ("as private as the replaced file was") and FOR-S3 6c are therefore not true as written.
    Fix: when the replaced file has an owner and history is inherited, the name keeps the REPLACED file's `owner` and `grants:`
    rows exactly: set those, remove every other `grants:` row of the moved file, whoever owned it.
    - Reach today: every caller passes the kernel principal (shell.rs:430; prefs, Linux, editor), for which both the write and
      the read check answer yes at once. So the new read check decides nothing today and no fixture exercises it. Ring-3 rename
      (fs/vfs.rs:3843) still refuses an existing name. The reachable case today is `mv -f` and a Linux rename.
    - Who can list and restore: only kernel code (Quarry) reaches the version calls (fs/unafs.rs:3931-3968), and they ask no
      access right. Restore and Open are confined to the session's home; the list is not. Not this round's, but a shared folder
      would need read_authz there first. An opened version is written with no owner row, so readable by all (ops.rs:1307), older too.

N5. The Linux O_TRUNC and rename(2) roads were compiled and never run, and `arroyo check` was not run. One x86 boot of both, on
    FAT and on a UnaFS root, and the one whole check, before landing.

## Conditions before the cloud gets the API

N1. `rename_over` has no public room function. Its rustdoc offers it under a permit, but rename_over_need (fs.rs:5056) is private.
    The cloud cannot size the list to ask a person about: the same defect as A1, for a new verb. Add `rename_over_room(..)`, as
    replace_fresh_room (:3949). The builder names it as open in QUEUE.
N2. `rename_over` cannot change the moved file's access rows in its own transaction. "A caller moves them first" gives, with
    autocommit on, a separate commit per row: a cut or a refusal leaves the person's file relabelled and not moved, or with an
    owner and without the grants. Staging them first (autocommit off) works, but then nospace_room does not own the transaction
    and the permit is not used. Add a parameter: attributes to set or remove on the moved inode, applied in the same transaction.
    The kernel is mostly safe today: with_unafs_write turns autocommit off, so rows and swap are one commit. The exception is a
    caller with no task identity (fs/unafs.rs:4230, falls to with_unafs), where the rows are commits of their own.

## (a) rename_over in the crate

- Cuts: one transaction (rename_once :4893, versions_carry versions.rs:497, own_commit). By the code, and by the test that fails
  every write in every mode on both drivers, the medium holds both files as they were or the new file with the whole ring.
- Full volume: without a permit the op itself runs first and may spend the metadata reserve; short of that, NoSpace, unwound, both
  files whole. With a permit the charge counts metadata as data, so it refuses early. No drop-then-refuse that I can see.
- Block accounting: no leak and no double free found. Ring entries move with their references; entries past the cap are released
  once; old.versions and old.chunks are emptied before release_inode, so it frees neither again; the old ring's own store goes
  with the old inode block (:2928). The tests end in a clean fsck.
- The merge can remove up to 9 versions at once without a yes (8 + 8 + 1 less 8). Counted in versions_dropped. It is the RINGCAP
  road made wider by `mv -f`; name it in that QUEUE row.
- An entry whose number is already taken gets a new, highest number, so it sorts as newest. Only a damaged ledger gets there.

## (c) The opt-out list (put_store_atomic)

- No person's document is on it: boot files, settings, Bluetooth bonds, the hardware report, a scratch copy.
- Password hashes and the bond store: no old copy is kept, but not for the reason the design gives. DESIGN says the accounts store
  is "written on FAT only". On an x86 UnaFS root it is /system/USERS.DAT (fs/sysleaf.rs; users.rs:3655), and holocron's
  BTBOND.DAT is there too (holocron.rs:1834). They escape because sysleaf::publish still unlinks and then renames.
  Correct the sentence, and write in sysleaf.rs that it must never move to a call that keeps versions. Its window with no accounts
  file is the one rename_over(keep = false) closes; worth doing, not a landing condition.
- keep = false still carries an EXISTING ring. A secret store that ever gained a ring would keep it for good. Bonds had none.
- I found no Wi-Fi password written to a file.

## (e) Plain unlink

Still releases the whole ring, uncounted, with no permit (versions_release versions.rs:540). As `rm` it is what the person asked
for, and it makes no room for another write, so it is outside R141. Two things are owed: count it, so a caller can say how many
versions went; and have the shell's `rm` say it. The QUEUE row records it as not closed. put_file still does it too, on purpose.

## My earlier conditions

| | as built |
|---|---|
| L1 | Closed. StreamOut fs/vfs.rs:4232-4257; export.rs:293; shotmask.rs:415; cp_over shell.rs:754. A failed stream drops `.new`. |
| L2 | Closed. permit_pick fs.rs:3546 leaves out versions that free nothing; drop_cost :3581 charges pinned blocks. Swept snapshot test in room_permit.rs, both drivers. |
| L3 | Suite closed by the builder's run at 3771e628a: 435 passed, 0 failed. `arroyo check` still owed (N5). |
| L4 | Closed. save_file fs/vfs.rs:4266 -> replace_contents -> replace_data; textedit.rs:479, shell.rs:570, export.rs:319. Same object, rows kept. |
| A1 | Closed. replace_fresh_room fs.rs:3949, the verb's own number. |
| A2 | Unchanged, as accepted. |
| A3 | Closed in the RoomPermit rustdoc, fs.rs:187. |
| A4 | Closed. The count is incremental in permit_pick. |
| A5 | Closed, permit_frees rustdoc :3631. |
| Assert | Closed. room_need :3419 for write_data and truncate_data. |
| Crash text | Closed, with_room_permit rustdoc. |
| Stale seq | Closed but for one named hole. seq_floor versions.rs:582 uses the root generation. The bound holds by induction, across a rebuild too. The remaining case (a build older than SR154) is in QUEUE as UNAFSPERMIT-OLDSEQ. |
| Three stale texts | Closed, 037048088. |

17c8bade2 (one declaration of _start): reads right, both users take the same address. Not built by me.

## Not checked

Hardware, x86 boot, the export's encoder. The commits under the merge. Symlinks: rename_over answers NotFound when the target name
is a symlink, where unlink + rename used to replace it; I did not look for whether the kernel makes any on UnaFS.
