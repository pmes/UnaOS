REVIEW: FAIL

Review of exec-pathauth `git diff 34eda5df7..c10cdcc19` (code tip d4f299e9a, 22 commits 0A..17 and 14b).
Read by sha only. No build, no QEMU. Logs read with awk. Scratch copies are under reviews/pathauth/r4/.

Verdict in one line: two small blockers, both in new code. B1 is a FAT orphan reap that frees clusters on whatever
card is in the slot now. B2 is a HOMEUID doubt that falls through to name-based access. With both fixed and the run
conditions met, this would be PASS WITH CONDITIONS.

## Blockers

### B1. A FAT orphan's chain is freed on whatever medium is in the slot at reap time

Where:
- fs/openobj.rs:72-75 `enum Reap { Fat(BlockSource, u32) }`
- the Pin drop at :117-119
- `fat_reap` at :549-557

What happens: the reap record carries only (source, first cluster). It does not carry the instance or the volume
serial. `fat_reap` calls `mount_source(source)` and then `free_chain(cluster)` on whatever answers now.

The sequence a program would use:
1. A Linux program opens a file on USB card X and unlinks it. This is the ordinary tmpfile pattern. The entry goes
   Orphan and its chain stays allocated, which is correct.
2. The person pulls X and inserts card Y in the same port. `removable::reconcile` gives Y a new instance. The pin's
   reads and writes then answer EIO through `fat_now`'s instance check, which is also correct.
3. The program closes the descriptor or exits. The drop queues `Reap::Fat(UsbN(k), cl)`.
4. `reap()` runs at the end of the syscall or at logout. It frees cluster `cl`'s chain on card Y.

Result: card Y's file at those clusters is now on free clusters. The next allocation on Y reuses them, so two files
share data. Another file's bytes are overwritten, and new data shows up inside it. This is exactly hole 4 ("clusters
that now belong to another file").

Smallest fix:
- Carry `pin.mk.inst` and the FAT volume serial (already in `ObjKey::Fat`) in `Reap::Fat`.
- In `fat_reap`, free only when `volbind::instance_of(source) == Some(inst)` and the mounted volume's serial matches.
  Otherwise log `dropped reason=instance-gone` (a lost chain on X is benign).
- Do the same in `fat_now` for `inst == 0` pins (boot FAT or store): compare the recorded volume serial, because the
  `State::Orphan` arm reads and writes the cached cluster with no media check.

Go-red leg: orphan on a pretend card, detach, attach a new instance, drop the pin. The new medium's FAT must be
unchanged.

### B2. A HOMEUID doubt opens the session with the home granted by name

Where:
- fs/users.rs:878-880: login continues when `ensure_home` errs ("the home is owed, not the login").
- `fat_home_judge`: `homeuid_read` returns `Err(UsersError::Volume)` for a record that fails its crc or has an odd
  length. `homeuid_migrate` errs on a write-vetoed store, or when HCRON/HOMEUID cannot be made.
- pathauth_core `boot_fat_read` / `boot_fat_write` grant `HOME/<name>` by NAME (`own-home`, `own_fat_home`).

What happens: when the judge cannot decide, nothing is parked, the login succeeds, and the name-based posture serves
`HOME/<name>` to whoever now holds the name. The undecidable case is supposed to refuse; here it falls through to
allow, which is the case hole 2 forbids. Ways to reach it:
- a corrupt or garbage record;
- a transient store error at the login;
- every login on a store whose posture vetoes writes (the migration cannot write `$DONE`, so every home stays unjudged).

Second half:
- `delete_park_home` returns `Ok(None)`, and the delete proceeds without parking, when `store_mount()` fails, or when
  `HOME` or the leaf answers an error other than NotFound.
- The record usually still protects the next same-name user, but only if the next judge can decide, and B2 above
  says when it cannot.

Smallest fix:
- When `ensure_home` returns an error from the judge (not from a fresh-home create on a read-only volume), set a
  per-session "home unverified" flag. `own_fat_home` and the boot-FAT `own-home` arm refuse `HOME/<name>` while it is
  set, and the glass says "Your home folder could not be checked; it is not opened this session".
- `delete_park_home` answers `Err(Volume)` (delete refused) on any error but NotFound.

Go-red leg: plant a 7-byte record for the witness user, log in, read `HOME/<user>/x`. It must be refused.

## Conditions (numbered, in full)

1. **Seat readers act at kernel authority (HIGH, pre-existing, not introduced here). Record it before merge.**
   Quarry and the shell never ask the authority:
   - Listing: `shell::vfs_ls_collect` (shell.rs:1891) uses `mt.read_dir`, and Quarry `collect` (quarry/live.rs:568)
     calls it.
   - Quick Look: quicklook.rs:258, `fileview::quicklook_body` → `read_capped` → `mt.read`, and `facet::decode_file`.
   - MIME sniff: quarry/columns.rs:358.
   - Launch: quarry/live.rs:1468, dock.rs:4912 and :5329.
   - shell `cat`/`head`/`tail`: shell.rs:1099..1238.

   All of these read with `MountTable::read`/`read_dir`, which take no principal. Quarry's mutations run as
   `KERNEL_PRINCIPAL` (quarry/ops.rs:21), fenced only lexically to `/home/<session user>` (`ns_check`).

   So a logged-in user can browse `/home/<other>` and `/var/orphans` (another user's unlinked-open files) in Quarry
   and Quick Look the contents. Search is filtered (14) while Quarry shows everything.

   Before merge:
   - an OPEN HIGH row in SECURITY.md and a QUEUE row;
   - SECURITY/LEDGER must not claim one authority for every file path.

   The fix arc (not this branch): these readers use `read_as`/`list_as` as `session_principal()` or `anon`, and
   Quarry ops run as the session principal.

2. **Pre-v6 row-less objects lock their owner out of writes (executor's Doubt choice).**
   - Every write door reaches `native_write_authz` (vfs.rs:1754), which asks `effective_row(.., None)`.
   - `native_read_gate` (vfs.rs:3690, used by `get_attr` :2227/:2241 and `query` :2271) and `unafs::read_authz` (the
     native SYS_OPEN evaluator) are also path-less.
   - A row-less object whose inode has `parent == 0` is therefore a Doubt for everyone but the kernel. Such objects:
     pre-v6 inodes, any inode on a non-`indexed()` superblock (fs.rs:3109 updates `parent` only when indexed), and
     bare `create_inode` objects.
   - The owner of such a file in their own home gets "permission denied (-EACCES)" on save, delete, and native open.
     Serial says `reason=doubt`; the glass says nothing more.
   - Reads through `read_as`/`authorize_read`/`open_read` pass the path and work.

   This is safe, but it locks people out. Before merge, either:
   - measure: count `parent == 0` non-system inodes on each track's root and say zero; or
   - pass `Some(path)` from every caller that has one (all `NativeBackend` write methods and `get_attr` do), and
     make the glass say "this file's permissions could not be checked".

3. **Existence oracle: state it or close it.**
   - Native SYS_OPEN still answers -EACCES for a present, refused name and -ENOENT for an absent one. The FAT lane's
     BUSX86-EQ shows it: `ls-other direct rc=-13` while bus `ls` hides the name. 14b changed the comparator to accept
     that divergence.
   - On Linux, `exec::bind` (linuxabi/exec.rs:56-62) maps NoSuchPath to -ENOENT without `hide_absent`, so `execve`
     of a guessed name in another home tells present from absent. `stat` of a filtered name in a READABLE directory
     (e.g. `/var/tmp`) also answers -EACCES against -ENOENT, so the listing filter does not stop a program that
     guesses names.
   - The design did not accept this in writing (R2.0 answer 1 covers only Doubt). Before merge, either:
     - route `exec::bind`'s NoSuchPath through `hide_absent`, and write in SECURITY.md that a guessed name's
       existence is visible through SYS_OPEN and stat (accepted residual, with the QUEUE row); or
     - fix SYS_OPEN the same way.

4. **Runs owed before merge (x86):**
   - (a) The FAT-root lane at d4f299e9a or later. 14b changed BUSX86-EQ and has not run. Both lanes ran at
     `133ea643` with a dirty-build suffix (`sha=133ea643-dbe583c`, `-dcd3e5f`).
   - (b) `lnx-logout` with busybox present. It printed `skip reason=no-busybox`; the "Linux programs ended" notice
     and the MAP_SHARED writeback at kill are unrun.
   - (c) `card-at-lock` with a session. It printed `skip (no session at the witness)` on both lanes.
   - (d) Real-path legs for the three witnesses that call internals:
     - execve: the leg calls `exec::bind`, not `execve`;
     - mmap writeback: `lnx-mmap-shared-after-logout` calls `write_obj` with no mapping and no logout, so its name
       claims more than it ran; rename it or make it real;
     - logout: the leg calls `end_for`, not `users::logout`.
   - (e) The B1 and B2 go-red legs.
5. **aarch64 (rev2 condition C, still open).** Nothing ran on aarch64. `final-arm*.log` are cargo builds. The
   aarch64 code in this diff is `bus_ls_as`, the genet `/fs` gate and all of `fs/` (openobj, volbind, the users
   HOMEUID path, effective_row). The SECURITY rows already say "aarch64 compile-checked only". Keep the rows open
   and keep pi-queue PATHAUTH3-ARM. This does not block the x86 merge.
6. **Logout must end every program of the closing principal, not one snapshot.**
   - `end_for` (linuxabi/mod.rs:1213-1223) takes one `proc::snapshot()` and asks each process to die asynchronously.
   - A `fork`/`clone` between the snapshot and the kill makes a child (principal copied at proc.rs:224) that
     survives into the next session, still acting as the old principal and holding its pins.
   - Fix: mark the principal ended before the snapshot. Clone and fork refuse for an ended principal, then loop
     until no live process carries it.
7. **`ObjKey::Path` pins do not keep their object.** Affected: exFAT, PTP, synthetic directories, and any backend
   without `fat_slot`. `read_obj`/`stat_obj` call `mt.read`/`mt.stat` by name with no principal (openobj.rs:292,
   :307), so a rename-and-replace on those volumes changes what a descriptor reads, and the volbind `Ended` state is
   not re-asked. The exposure is limited, because the volume is bound to one principal and that principal's
   programs end at logout. Write it in SECURITY.md next to "cwd stays a path".
8. **delete_user rollback is silent when the unpark fails.** `delete_unpark_home` logs `restored=false`, and the
   next login finds no home and makes a fresh empty one. The old data sits in `HOME/<uid>.<n>`, invisible to the
   person. Say it on the glass, or refuse the next `ensure_home` while a parked home of the live uid exists.
9. **The HOMEUID migration binds homes by today's name**, `id_of(name)` in `homeuid_migrate`. A home whose user was
   deleted and recreated before this kernel lands goes to the new user once. Accept it in writing in the SECURITY row
   (one-time, pre-existing inheritance), or migrate only homes whose native or HCRON evidence names the uid.
10. **C5's debug assert was not added.** I accept the departure: a `Pin` drop does no I/O (openobj.rs:97-143 only
    touch `OPEN` and `REAP` under `without_interrupts`; `reap()` runs at quiet points), so the deadlock C5 guarded
    against cannot occur. Write that reason in the commit note or the SECURITY row.

## Hole-by-hole answers

1. **Doors and who each one asks as.**

   Linux ABI (x86 only). Every door uses the captured `p.principal`. `who()` is read only in `run_inner`
   (linuxabi/mod.rs:779).
   - open/openat (2, 257) and creat via O_CREAT: `stat_full` (open_read and hide_absent), `authorize_write(Modify)`,
     `create`, `open_obj`.
   - stat/lstat/newfstatat/statx (4, 6, 262, 332), access/faccessat (21, 269), chdir (80), chmod/fchmodat (90, 268):
     `stat_meta` / `open_read` as the person.
   - readlink (89, 267): as the person.
   - mkdir/mkdirat (83, 258): `may_write_at(Create)`.
   - unlink/rmdir/unlinkat (84, 87, 263) and rename (82): `may_write_at`, then `mt.unlink`/`remove_dir`/`rename` as
     the person.
   - truncate (76): `open_obj(write)`. ftruncate/fallocate (77, 285): the pin.
   - getdents (217): `list_as` at open time.
   - mmap (9): the descriptor's pin, which needs read, and write for shared writable maps.
   - execve (59), the `linux` verb and dlopen: `exec::bind` / `ldso` as the person.
   - sendfile (40): through descriptors.
   - Accepted as no-ops: chown/lchown/fchownat (92, 94, 260), fchmod/fchown (91, 93), and setuid/setgid/setres*
     (105, 106, 113, 114 return 0). None changes the principal.
   - Not implemented, so ENOSYS and no door: link/linkat, symlink/symlinkat, renameat/renameat2.
   - openat with a dirfd resolves the base from the dir pin's current path (`current_path`), then asks as the person
     by path.
   - Descriptor I/O goes by pin: native by inode id, with writes re-asked as `pin.who` while named; FAT by slot plus
     `fat_obj_live` plus the instance check, with writes re-asked while named. See B1 and condition 7 for the gaps.

   Native (both arches):
   - bus `ls` is now `busx_ls_as`/`bus_ls_as` as the caller.
   - SYS_PATH_*, spawn_path, SYS_OPEN and the other bus verbs are unchanged since rev2 apart from the `Want` plumbing.
     They ask as the caller's principal, and I did not re-audit them this round.

   Kernel readers acting for a person:
   - search (`fs/search.rs`) and filesearch: as the session principal or `anon`.
   - Quarry, Quick Look, the shell, launch from Quarry or the dock, MIME sniff: as the KERNEL. See condition 1.
   - Drag and drop and thumbnails go through Quarry ops / facet: kernel.
   - genet `/fs`: compiled out unless `genet_fsroute`.

2. **Doubt.**
   - Unreadable inode, depth over 64 and a cycle all give Doubt, and the answer is -EACCES. `hide_absent` never maps
     a Doubt (leg `doubt-not-enoent`).
   - The 0B legacy home refuses on doubt and nothing is renamed (`home_setup`), which closes rev2 condition B. 0A's
     retry closes rev2 condition A.
   - The store-volume posture holds.
   - Not closed: B2 (an undecidable HOMEUID record leads to name access) and condition 2 (a pre-v6 object refuses its
     owner).
   - A volume that did not answer gives EIO at `fat_now` and refusal at `bind_check`.
3. **Captured principal.**
   - setuid is a no-op and execve keeps the principal; both sound.
   - Descriptors do not cross logout, because the programs are ended (with the race in condition 6).
   - Writeback after delete: `delete_user` is refused for the logged-in user, and logout ends the programs first, so
     a deleted account's pin can exist only through the condition 6 race.
4. **Pins.**
   - Native ids are never reused: `create_inode_inner` pushes `imap.len()`, so a freed id answers NoSuchPath.
   - Bind and unlink are serialized on MOUNT. A native orphan moves to kernel-owned `/var/orphans/<id>` and is
     emptied at boot.
   - FAT deferred free is sound, apart from B1. Rename makes the pin Gone (fails closed).
   - A swapped card answers EIO on I/O when the instance is non-zero. It is unprotected when the instance is 0 (boot
     FAT or store); fold that into B1.
   - No lost-cluster scavenger exists in fat.rs.
5. **Scratch.**
   - Native root: the boot stamp re-rows `/var/tmp` and `/var/tmp/linux` every boot. A squat (another row) is held
     aside and made fresh (C9). `/var` is a machine tree, so no user can make `/var/tmp` first. Sound.
   - FAT root: `home_prefix` still makes row-less `/var/tmp/linux`, but the boot-FAT create and write posture denies
     every non-kernel principal there (`rowless`/`unnamed-tree`). It is closed, not open; it only means an anon Linux
     program has no scratch on a FAT root.
6. **Cards.**
   - Unbound (nobody logged in) refuses everyone but the kernel. Login binds it.
   - Logout ends a removable card and returns a fixed disk to Unbound (C3).
   - The lock screen keeps the session (C4); the leg is unrun.
   - Homes on a foreign FAT read only for the session principal.
   - HOMEUID records are read only from the store volume (`store_mount`). A card's own HCRON is kernel-only to
     programs. Forging a record needs offline write access to the store medium. The 4-byte legacy form has no crc
     and is trusted as the live store's; that is acceptable only because HCRON is kernel-only.
7. **delete_user.**
   - The park comes before the flush and is rolled back on failure (leg `delete-user-rollback`).
   - Gaps: B2's second half (`Ok(None)` on store error) and condition 8 (a silent unpark failure).
   - uid reuse: uids are never reissued in one store. A recreated store draws a random 24-bit base, and FAT records
     carry the store id. Native homes are not parked, but their rows name `user:<n>#<uid>`, so a new same-name user
     with a different uid is held by `home_setup`. The residual risk is a 1-in-2^24 uid collision after a store reset.
8. **Listings.**
   - `list_as` filters with one `open_read` per entry, and Doubt hides the entry.
   - The boot-FAT kernel-only names are hidden.
   - The SYS_OPEN -EACCES-for-present behaviour is unchanged and leaks existence of a guessed name. The design did not
     accept it in writing. See condition 3.
9. **Logout.**
   - The person sees "Linux programs ended: N Linux program(s) were closed when you logged out. Anything they had not
     saved is lost."
   - MAP_SHARED pages are written back at kill as the opener.
   - Unsaved buffers in the programs are lost, and the notice says so.
   - Unrun: condition 4(b).
10. **genet.**
    - The routes answer NotFound unless `genet_fsroute`, which neither `genet` nor `nettest` implies.
    - `genetfs-gate.sh` reds on any non-comment `UNAOS_GENET_FSROUTE` in `scripts/image-line*.env`, and on zero env
      files. It is wired into `./arroyo check`.
    - There is no raw-features knob that could bypass it. Sound.
11. **Executor departures.**
    - Sound:
      - R1b non-string owner = no-match;
      - 3's `/.held-vartmp-<k>`;
      - 6's keying by block source (re-insert = new instance);
      - 7's stat-only pin asked as a read;
      - 11's EBUSY when `/var/orphans` is unavailable;
      - 12's FAT rename/shrink fails closed;
      - 13's FAT dirfd ENOENT;
      - 14's per-entry `open_read`;
      - 16's mirror and native store id 0;
      - R1c's park-in-place.
    - Sound but owed:
      - R1b's path-less Doubt (condition 2);
      - 9/10/15 witness shortcuts (condition 4d);
      - 11's missing assert (condition 10);
      - 14b's comparator change (condition 3 and 4a).
    - Not sound: R1c's "unreadable record means `UsersError::Volume`", because the caller ignores the error (B2).
12. **Ran versus compiled.**
    - Ran (x86, at 133ea643 dirty): both lanes reached `holes=0 ... PASS`. Go-red gave `holes=1
      served=[scratch-grantee-unlink] FAIL`.
    - Compiled only: aarch64 everything; 14b.
    - Skipped: `lnx-logout`, `card-at-lock`.
    - Must run before merge: condition 4 (a)-(e).
13. **Guarded files.** `git diff --stat 34eda5df7 c10cdcc19` touches none of player.rs, keymap.rs, una-abi, xhci/mod.rs,
    quartzite, bandy, text.rs or audio_core.

## What I did not check

- The native SYS_PATH_*, spawn_path and SYS_OPEN bodies beyond the diff (unchanged since rev2).
- `native_obj_path`'s 64-step walk under a concurrent rename.
- The exFAT/PTP write paths beyond `authorize_*`.
- The x86 FAT-direct descriptor table.
- Whether any track root actually holds `parent == 0` user inodes.
- Performance of the per-entry `open_read` listing filter.
