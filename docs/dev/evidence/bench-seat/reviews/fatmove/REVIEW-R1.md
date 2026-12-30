REVIEW: PASS WITH CONDITIONS

exec-fatmove, `git diff 7012d3d8b..20429d8fc` (code tip b59cffcad). Read-only, every file read by sha. Copies are in
/home/pmes/src/github.com/pmes/exec/scratch/reviews/fatmove/ (code.diff, fat.rs, fat.base.rs, replace.rs, vfs.rs,
syscall.rs, removable.rs, unafs.rs, DESIGN.md). Nothing was built or run.

Why not FAIL: by reading the code, I found no path that loses or corrupts a file, retires a name it should not, frees
a cluster, or hangs the machine. One thing I checked hardest and cleared: `reconcile` locks MOUNTED and then RESOLVING
in one `||` expression, while `resolve_task` locks RESOLVING and then MOUNTED. That looks like a lock-order inversion
between the main loop and the task. It is not one: Rust drops the temporaries of each lazy-boolean operand at the end
of that operand (Rust reference, destructors: "Each operand of a lazy boolean expression"; example "Dropped before the
first ||"). So the MOUNTED guard is released before RESOLVING is taken. The aarch64 half has run on no lane.

## (1) resolve_duplicates

- **It never frees a cluster or writes the FAT, on any path.**
  - The walk only reads (`walk_dir_sectors`, `collect_chain`, `fat_entry_copy`).
  - Its only writes are directory sectors: `resolve_retire_if` writes one sector under DIR, and `lfn_retire_prior`
    writes the earlier sectors of the retired name's long-name run. On the EL0 volume it also writes the owner store
    (`acl_move`, `acl_clear`).
  - It has no `free_chain`, `set_fat_entry` or claim call.
  - Every error path (read error, more records than the cap, volume slot busy, FAT read, group, fields, open, rows,
    acl, stale) answers "left" or "skipped" and writes nothing more.
  - M-R1 goes red when a free is added.
- **It never retires a name it should not.**
  - The walk skips:
    - deleted (0xE5) slots, long-name slots and volume labels;
    - `.` and `..`;
    - heads below 2 and heads outside the volume;
    - a head whose FAT entry is free or bad.
  - It leaves alone:
    - any group of size other than 2 (three names included);
    - two different sizes;
    - a file paired with a folder;
    - fields that differ (bytes 11..18 and 20..32, so everything but the access date);
    - owner rows that differ (4);
    - an open slot.
  - Each folder is walked once (the `seen` set), so a folder pair's children are not counted twice.
  - At the retire, under DIR, it re-reads both slots: name, head, and fields equal. A change since the walk (an EL0
    unlink, a write that published a new size) answers Stale and the pair is left.
- **The keep rule.**
  - A file pair keeps the lower (lba, off).
  - A folder pair keeps the name whose parent its `..` names, with 0 mapped to the root key (M5). Otherwise it keeps
    the lower slot.
- **The 65536 cap** counts only records with a head of 2 or more. Past it, nothing is resolved and the skip is logged.
  That is safe.
- **`open` is checked under the right lock.**
  - `slot_open` runs inside `ns_hold`. `sys_open`'s incref is serialized by the same NAMESPACE hold, and that hold
    stays in place through the 0xE5 write and the row clear. So no descriptor can open between the check and the
    retire.
  - It counts every row with refcount > 0, pending rows included, which is conservative.
  - On x86, `slot_open` is always false. That is right only because a removable stick is resolved before MOUNTED and
    the Default volume is resolved by the fixture only.
- **The pair test and rows.**
  - Rows 0 or 2: the row is moved to the kept slot. Rows 1 or 3: no move. In every case the retired slot's row is
    cleared after the 0xE5.
  - Owner rows compare by asid, gen, principal and every grant.

## (2) M1 order (fs/fat.rs:7618-7633)

The order is `m` (`acl_move`), then `e` (the 0xE5 compared under DIR, plus `lfn_retire_prior`), then `c` (`acl_clear`
of the retired slot). The cuts:

- **After `m`:** rows on both slots, which is stricter. The next boot's rebuild reads rows 3 (equal) or 2, and the
  pair is resolved again.
- **After `e`:** the kept name is owned. The retired slot keeps a durable row on a free slot until `c`.
  - A row on a free slot is stricter, never looser.
  - But a future file created in that slot, or with that name in the root, adopts the old owner at the rebuild. The
    person who made it is locked out. That is fail-closed. Say it in the cut table.
- **After `c`:** done.
- **A Stale retire** after `m` leaves rows on both slots, as stated.
- M-R4 is red when `e` is placed before `m`.

## (3) The builder's departures

- **Durable owner row only for a ROOT destination: not a blocker.**
  - Today, at 7012d3d8b, a move across directories calls `acl_clear` FIRST (vfs.rs, base). An owned file moved into a
    folder becomes public immediately and stays public.
  - With this branch it stays private until the next reboot. After the reboot it comes back public. That is the
    ledgered SO35 class: any owned file outside the root has a RAM-only row.
  - So this branch narrows the window, not widens it.
  - The resolve can create the same state on its own: a root/subfolder pair where the subfolder name is the lower slot
    and only the root slot has a durable row. On FAT16 the root region always comes before the data, and on FAT32 the
    root chain usually starts at a low cluster, so the kept name is almost always the root one. It inverts only when
    the root's chain grew into clusters past the subfolder's.
  - Conditions 2a and 2b below.
- **`fat_acl_move` as one `native_acl_write`: sound.** Owner and grants go in one journaled write. If the RAM row then
  fails, the durable row written just before is cleared, so `false` means nothing changed.
- **The `rename_lfn_in_dir` step before R1: sound.**
  - The row is copied before any directory write.
  - If the rename then fails before writing, the new slot does not name the chain, so FatBackend clears that slot's
    row (vfs.rs ~1607).
  - If it fails after writing, the live names decide.
- **M2 not fully met: acceptable.** The `open` reason covers descriptors held by EL0 tasks spawned before
  `u7_launcher`. Other EL0 state keyed by slot (the bus verbs) re-checks its slot under NAMESPACE. QUEUE EL0SPAWNS
  stands.

## (4) The removable resolve task (fs/removable.rs:269, :682, :688)

- **It never runs on the main loop.** `reconcile` only pushes to RESOLVING and spawns the task. The x86 main loop
  takes no `vol_lock` and does no walk.
- **The mount is published only after the resolve, on every path.**
  - `mount_source` failing, the resolve answering skipped (busy, read error, cap), or a stick pulled mid-resolve (reads
    fail, so skipped): each still goes on to publish the mount, after the resolve.
  - The publish sets `SEEN_GEN = MAX`, so the next `service` pass reconciles against the live registry and sees a
    pulled stick as detached.
  - Side effect: a pulled stick shows "Disk mounted" and then "Disk ejected".
- **Lock order:** MOUNTED and RESOLVING are never nested the other way round (see above).
- **Gaps, condition 5:**
  - `sched::spawn` returns `()`. If the task never runs (no scheduler, no core), the stick stays in RESOLVING: never
    mounted, its name held.
  - `video::notify` and `witness()` were only ever called from the main loop before. I did not check that they are
    safe from a task on another CPU.
  - No lane exercises this path.

## (5) Lock order against the R18 code

- **Resolve:** volume slot (`vol_lock`, the whole run), then NAMESPACE per pair, then (`acl_move`: MOUNT, then
  OWNED_FILES), then DIR in `resolve_retire_if`, then (`acl_clear`: MOUNT).
- **FatBackend rename:** volume slot, then NAMESPACE, then the step (MOUNT, OWNED_FILES), with DIR not held. The step
  runs after `create_in_dir` returns and before `with_dir_lock_src`, and in `rename_lfn` before the hold.
- **The reaper:** `vol_try_lock` then FAT_MUTATION only, never NAMESPACE.
- **EL0:** NAMESPACE then DIR.
- No inversion.
  - The resolve's volume-slot hold makes the reaper requeue for the length of the walk. Under R18 condition 1 that is
    a spin at 100%, bounded.
- `name_gone` is untouched: an open slot is never retired, so no row is involved.
- NAMESPACE is now held across owner-store disk writes (`native_acl_write`, `native_acl_clear`), in FatBackend rename
  and in `resolve_pair`. M10 allows this, but it contradicts unafs.rs:1044-1050 (K5B: "the FAT NAMESPACE lock is no
  longer held across any ACL disk write") and the R16 comment in vfs rename. Condition 3.

## (6) Witness-only hooks

- `rtrace::step` is an `#[inline(always)]` no-op without witness. `ROWS_DIFFER` and `fx_rows_differ` are
  `cfg(witness)`; `acl_rows`'s hook block is `cfg(witness)`. `fx_plant_pair`, `movewin_plant` and
  `movewin_plant_check` are `cfg(witness)`.
- The legs drive the real code:
  - `resolve`, `rskip`, `rcross`, `fields` and `rdir` call `resolve_duplicates` and `move_entry` directly.
  - `rorder` records calls placed in the real `resolve_pair`.
  - `rowmismatch` forces only `acl_rows`' answer and then goes through the real "left" path.
- Limit: on x86 `acl_move` and `acl_clear` do nothing, so `rorder=ok` proves the call order, not that a row moved. The
  row move is MOVEWIN-OWN on aarch64, and that is owed.

## (7) X86NOWITNESS

- At 7012d3d8b, fs/fat.rs:7109 has an unconditional `static DIR_DEPTH: AtomicU32`. The import at :61-62 is
  `cfg(any(aarch64, witness))`. So an x86 kernel built without witness does not compile there.
- Shipping x86 media is witness-off (arroyo DEFAULT-QUIET: only the batteries arm witness). Plainly: exec-fatreplace at
  7012d3d8b does NOT build the shipping x86 configuration. A merge at that sha is a blocker for that branch.
- exec-fatreplace's tip a99848f93 ("DIR_DEPTH spells its AtomicU32 path") fixes exactly that line. a99848f93 is not in
  main.
- Owed before merging fatreplace: one x86 type-check without witness at a99848f93. That error was the only one
  reported, but a name-resolution error can hide later ones.
- exec-fatmove is cut at 7012d3d8b and must be rebased onto a99848f93. Its own new code reads clean without witness:
  every hook is cfg'd, and `RESOLVING` is used on both arches. The builder's aarch64 `baremetal` check without witness
  was rc=0.

## (8) Guarded files

Untouched: 7012d3d8b..20429d8fc changes only aarch64/syscall.rs, fs/fat.rs, fs/fat/replace.rs, fs/removable.rs,
fs/vfs.rs, scripts/specs/x86-fat.spec and docs. player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy,
video/text.rs and audio_core are not in the diff.

## Conditions

1. **M9 gap: a row is left on the withdrawn stub** (fs/vfs.rs ~1600-1611).
   - When the move fails and the source no longer names `first` (Ok(1): a replace swapped its head), both
     `slot_names` answer false. Neither branch clears, and the row copied to the destination stub's slot stays on a
     free slot. If the destination is the root, that row is durable too.
   - Fix: clear the destination row whenever the destination does not name `first`, whatever the source reads.
2. **Owner rows outside the root.**
   - (a) Record in LEDGER SO35 or SECURITY: a move of an owned root file into a folder is private only until the next
     reboot. The base made it public at once.
   - (b) Either keep the root name of a root/subfolder pair when only the root slot has a durable row, or state the
     inversion (a root chain grown past the subfolder's clusters) as a residual.
   - Or fail closed: refuse to move an owned file out of the root until SO35 lands.
3. **NAMESPACE (IRQ-masked) over owner-store I/O.** Update the K5B text (unafs.rs:1044-1050) and the R16 comment in vfs
   rename to the M10 exception, and state the worst span (one journaled `native_acl_write` plus one
   `native_acl_clear` per pair or move).
4. **X86NOWITNESS** as in (7): no merge of exec-fatreplace below a99848f93, one non-witness x86 type-check there, and
   exec-fatmove rebased onto it.
5. **Removable resolve.**
   - Handle a task that never runs: publish the mount or time out, and say so.
   - Confirm that `video::notify` and `witness()` are safe off the main loop.
   - Add a lane leg with a dirty stick.
6. **The cut table** should name the stale durable row on a retired or moved-from free slot, and the adoption by a
   later same-slot or same-name file at the rebuild (fail-closed lock-out).
7. **aarch64 unrun:** MOVEWIN-OWN, M-R4's public row and the row move through `FatBackend::rename` are owed to one
   `./arroyo kernel8-test`, as stated.

## Not checked

- Whether `find_located` resolves the durable key when the kept entry has a long name.
- Every EL0 spawn before `u7_launcher`.
- x86 Sdhc (SDHCRESOLVE).
- The design text beyond the executor notes.
