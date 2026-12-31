# MOVEWIN R2: the cross-sector move by reference, and a resolve at mount that frees nothing

Status: DESIGN ONLY, per SEAT-DECISIONS.md (2026-12-15). It replaces `move-window.md` (R15). By-copy is
withdrawn. Line numbers are at branch `exec-fatreplace` 7012d3d8b. File paths are under
`unaos/crates/kernel/src/` unless named.

## What changes (four things, nothing else)

1. **The move stays by reference, in the order built today.** First the destination is named, then the source is
   retired (`FatFs::move_entry`, fs/fat.rs:3795; the hold is at 3838). A cut between those two writes leaves two
   live names on one chain. Every byte stays reachable from either name.
2. **The destination copies the whole source entry except the name.** Today only the attribute byte is carried
   (fs/fat.rs:3825-3832; `write_dir_entry_fields_if`, fs/fat.rs:7287, writes head and size).
3. **The aarch64 owner row follows a relocated entry.** Today `FatBackend::rename` (fs/vfs.rs:1580-1587):
   - clears the row before a cross-directory move (`acl_clear`), so the moved file loses its owner;
   - on a same-directory rename, refreshes the name at the OLD slot (`acl_rename`), which is wrong when
     `rename_lfn_in_dir` relocates the entry.
4. **One resolve at mount.** It runs only on a volume that came dirty, and once per boot on the EL0 volume. When two
   live short entries name the same first cluster with the same size, it retires one name. It frees no cluster,
   ever.

## 1. The move (unchanged order)

Writes of a cross-sector `move_entry`, in order:
- **W1** `create_in_dir(dst_parent, new_leaf, attr)`: the destination stub, 0 clusters (fs/fat.rs:3836).
  - Growing a full parent adds a zeroed cluster and a FAT link first (today's `create_in_dir`).
- **W2** under DIR: the destination slot gets the source entry's bytes 11..32, compared against the stub
  (name, first == 0). See 2.
- **W3** under the same DIR hold: the source short entry becomes `0xE5`, compared (name, head)
  (`mark_dir_deleted_if`, fs/fat.rs:7257).
- **W4**: the source's LFN slots in earlier sectors are retired (`lfn_retire_prior`, fs/fat.rs:6399).

The same-sector case stays one write: W2 and W3 land as one sector write (fs/fat.rs:3838, `dlba == src_lba`).

`rename_lfn_in_dir` (fs/fat.rs:6528) relocating (`!in_place && !fold`, 6559-6572) has the same shape:
- **R1**: the new run and new short entry are written;
- **R2**: the old short entry and run are retired.
A cut between them leaves two names on one chain. The resolve below handles both shapes; nothing else is added to
either function.

The answers after an error are unchanged (R16/R17: Stale only when nothing of the move is left, else Io).

## 2. Copy every field but the name

In the hold at fs/fat.rs:3838, the source sector `b` is already read and compared.

- **Cross-sector:** replace `write_dir_entry_fields_if(dlba, doff, Some(&dname), 0, head, sz)` with
  `write_dir_entry_copy_if(dlba, doff, Some(&dname), 0, &b[src_off + 11..src_off + 32])`. It is appended at the
  tail of fs/fat.rs (LAWS §5).
  - It does one compared sector RMW: it checks the 11 name bytes and first == 0, then copies bytes 11..32: attr,
    NTRes case bits, create tenth/time/date, access date, head hi, modify time/date, head lo, size.
  - The 11 name bytes stay the destination's.
- **Same-sector:** the same 21 bytes are copied from `b[src_off+11..]` to `b[doff+11..]` before the one write.
- `create_in_dir` keeps writing the stub with `attr`. W2 then overwrites it with the source's bytes.

## 3. The owner row follows the entry (aarch64 EL0 volume, `acl_on`)

New helper in arch/aarch64/syscall.rs, appended at the file tail:
`pub(crate) fn fat_acl_move(old_lba, old_off, new_lba, new_off, new_name) -> bool`.
- It reads the row (`owned_snapshot_row`, 5864; `owned_owner_ppid`, 5919).
- A public file has no row: answer `true`, no I/O.
- Otherwise it writes the durable row at the new slot (`native_persist_create`, 17918, then `native_persist_grants`,
  17983), then sets the RAM row (`owned_set_owner`, 5549; `owned_restore_grants`, 5905).
- It does NOT clear the old row; the caller does that after W3.

It is wrapped as `replace::acl_move` beside `acl_rename` (fs/fat/replace.rs:2451).

`FatBackend::rename` (fs/vfs.rs:1580-1587) in the new order:
1. `move_entry` / `rename_entry` are unchanged up to W1. W1 returns the destination slot. A new
   `FatFs::move_entry_at` hook passes `(dlba, doff)` out before W2; the same applies to `rename_lfn_in_dir`'s new
   run end.
2. `acl_move(old -> dest)`. If it returns false: withdraw the stub (today's unwind) and answer `Backend("acl")`.
   Nothing named yet.
3. W2, W3, W4 as today.
4. `acl_clear(old slot)` (fat_acl_clear, syscall.rs:28017).
5. The same-directory in-place 8.3 rename (no relocation) keeps `acl_rename`.

Cut states of the row:
- After step 2 and before W2: rows at both slots. The destination row sits on the stub.
- After W3 and before step 4: a row stays on the now-free source slot. A later create in that slot replaces it
  (`owned_set_owner`). An `O_PUBLIC` create there would read as owned: stricter, never looser. This is the same
  class as `sys_unlink`'s window between `0xE5` and `owned_clear`.

## 4. The resolve at mount

`FatFs::resolve_duplicates(&self, why: &str) -> Resolve` is appended at the tail of fs/fat.rs. It returns
`{scanned, pairs, retired, left}`.

**Walk.**
- Breadth-first from the root, every directory chain sector read once.
- One record per LIVE short entry `(first, size, is_dir, lba, off, parent_first, name11)`.

**Skips** (never a candidate):
- byte 0 is `0x00` or `0xE5`;
- attr `0x0F` (an LFN slot);
- attr & `0x08` (a volume label);
- the name `.` or `..`;
- `first < 2`, or `first >= cluster_count + 2` (empty files all share first 0 and are never touched);
- FAT[first] is `0` (free: a broken entry), or is the bad-cluster mark (`0x0FFFFFF7` FAT32, `0xFFF7` FAT16).

**Cap.** More than 65536 records: resolve nothing and log `skipped`. Memory is about 32 B per record, 2 MiB at the
cap.

**Group** the records by `first`:
- Exactly two, with equal `size` and equal `is_dir`: a **move pair**. Retire one.
- Anything else (three or more names, or different sizes): **left**. A write after a cut, or another OS's
  cross-link. Logged and not touched.

**Which name is retired** (deterministic; either result is a valid before or after of the move):
- **Files:** keep the entry with the lower `(lba, off)`; retire the other.
- **Folders:** read the child's `..` entry (the second slot of its first sector). Keep the name whose parent's
  first cluster equals that `..` value. If both or neither match, keep the lower `(lba, off)`.

**Retire** (under DIR, per pair):
- `mark_dir_deleted_if(lba, off, Some(&name11), first)`, then `lfn_retire_prior` for its earlier-sector LFN slots.
  A compare miss: leave the pair and log it.
- Then, on the EL0 volume: if the kept slot has no owner row and the retired slot has one, `fat_acl_move(retired ->
  kept)`; then `fat_acl_clear(retired)`.
- `free_chain` is never called, and no FAT entry is written. The only writes are directory sectors and, on EL0, the
  owner store.

**When it runs:**
- **Removable volumes** (x86 only, `removable.rs`; M3: `removable::bind` returns early off x86 and nothing calls
  `service` on aarch64): at mount, when `came_dirty` (removable.rs:259), before the volume enters MOUNTED, in a task
  (M7), never on the x86 main loop. The FAT[1] clean-bit clear stays at the first write (UNPLUG B703). The
  resolve's own directory writes are that first write, so they clear the clean bit as any write does.
- **The aarch64 EL0 SD volume:** once per boot, in `u7_launcher` right after `atr_maybe_boot_rebuild()` (M2), before
  the EL0 fixture chain that task runs. That volume has no managed clean bit, so every boot is treated as dirty.
  - The walk costs one read of every directory sector.
- **x86 Default:** not run. The boot FAT is read-only for every principal (R99); only fixtures write it.
- **x86 Sdhc (the internal SD reader, writable since R59, mounted by bootdisk):** NOT hosted. RESIDUAL, QUEUE
  SDHCRESOLVE: `bootdisk::bind` rebuilds the mount table per verb from any caller context, so it has no "first mount
  per boot" event to hang a task on, and the Sdhc mount carries no came-dirty fact (FAT[1]'s clean bit is read only by
  `removable.rs`, over the USB registry). Hosting it needs a mount-state record for Sdhc (a MOUNTED twin), which is a
  redesign of that mount path. Until then a cut pair on a card in the internal reader stays two names.

**Lock order (M6).** The volume slot (`vol_lock`, fs/fat/replace.rs:207) for the run, then per pair NAMESPACE (EL0
volume), then DIR. NAMESPACE is never held across the walk.

**Retire order on EL0 (M1).** Row copied to the kept slot (`fat_acl_move`, only when the kept slot has no row), then
`0xE5` plus `lfn_retire_prior`, then `fat_acl_clear(retired)`: the move's own order.

**What counts as a pair (M4).** Both slots' bytes 11..32 equal except the access date (18..19); on EL0 the owner rows
equal or exactly one slot has one; no live descriptor on either slot. Anything else is left and logged. Pairs left by
older code (the stub's fresh times differ from the source's) go to a checker.

**Folders (M5).** A `..` of 0 is the root. `move_entry` still refuses directories (fat.rs:3808), so UnaOS makes only
same-parent folder pairs; for those both names match and the lower (lba, off) wins.

**A planted name.** Someone who can write the card on another machine can plant a second entry on a system file's
chain at a lower (lba, off); the resolve then keeps the planted name and retires the real one, and on EL0 the owner row
follows. This gives nothing that write access to the card does not already give: that writer can delete the name or
cross-link the chain directly.

## On-disk state after a cut at each write

| Cut after | Directory state | FAT | Next mount (resolve) | A foreign OS |
|---|---|---|---|---|
| nothing | source only | unchanged | nothing | source only |
| W1 dir grow | source; parent has one more zeroed cluster | one cluster linked to the parent | nothing | an extra empty directory cluster (valid) |
| W1 stub | source, plus an EMPTY destination entry (0 clusters, fresh times, the source's attr only; W2 overwrites them) | unchanged | nothing (first 0 is skipped). Residual: a visible empty file of the new name | the same two files |
| row write (EL0) | as W1, plus an owner row on the stub slot | unchanged | nothing | as W1 |
| W2 | TWO live names, ONE chain, the same size and fields | unchanged | retires one name (rule above), frees nothing | two names on one chain; see residual |
| W3 | destination only; source `0xE5` | unchanged | nothing | destination only |
| W4 | as W3, earlier LFN slots retired | unchanged | nothing | as W3 |
| row clear (EL0) | as W4 | unchanged | nothing | as W4 |

A cut between W4 and the row clear (or a refused clear, logged `[fat] move: old owner row not cleared`) leaves a STALE
durable row on the free source slot (when that slot is in the root). At the next boot's rebuild a later file created in
that slot, or with that name in the root, ADOPTS the old owner: its maker is locked out of it. That is fail-closed
(stricter, never looser), and it is the same state the resolve's own cut leaves (below).

Cuts of the resolve itself (EL0 volume, M1):

| Cut after | State |
|---|---|
| row copy | the pair, rows on both slots (stricter); the next resolve sees equal rows and retires |
| `0xE5` (+ LFN) | the kept name, owned; a stale row stays on the free retired slot: at the rebuild a later same-slot or same-name root file adopts that owner (fail-closed lock-out of its maker) |
| retired row clear | done |

The relocating rename is the same table, with R1 in place of W1+W2 (the new run and its short entry naming the
chain) and R2 in place of W3+W4.

**Residual (stated, not closed).** Another OS that mounts the dirty card before UnaOS does, runs no checker, and
deletes one of the two names frees the chain the other name still holds. A checker run there (`chkdsk`,
`fsck.fat`) reports a cross-link instead.

## Test (x86 lane `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`; aarch64 compile-only)

All legs are in `fx::movewin` (fs/fat/replace.rs, the `movewin` fixture).

**`resolve`.**
- Leg 1 of the cross pair (CUT at write 2) leaves `dup`.
- Snapshot the chain (`chain_clusters(head)`) and every FAT entry on it.
- Call `fs.resolve_duplicates("fixture")`, then report:
  - `one` when exactly one of SRC/DST names `head`;
  - `nofree` when every snapshotted FAT entry reads the same value.
- Expected `resolve=one,nofree`.

**`rskip`.**
- In `FRMWS`: two empty files (first 0), one folder (its `.`/`..`), and the root's volume label.
- Then resolve, and expect `rskip=ok`: nothing retired, every name still listed.

**`rcross`.**
- A second entry made by `write_dir_entry_fields_if` pointing at a live file's head with a different size.
- Resolve, expect `rcross=left`: both names stand. Then clean up by marking the made entry `0xE5`.

**`fields`.**
- A source with attr `0x22` (hidden+archive), NTRes `0x08`, and a nonzero create time, moved across directories.
- The destination's bytes 11..32 must equal the source's (head and size included): `fields=same`.

The FATREPLACE line gains `resolve=one,nofree rskip=ok rcross=left fields=same`. The x86-fat.spec REQUIRE follows,
and the pass condition requires all four.

Legs added by M11: `rowmismatch=left` (rows differ, nothing retired; on x86 a witness-only "rows differ" answer),
`rdir=one` (a same-parent folder pair from a relocating `rename_lfn_in_dir` cut after R1), and on aarch64, owed, a
planted pair whose retired slot is owned (`:: MOVEWIN-OWN: kept_owner=yes retired=gone -> PASS ::`).

**Go-red (one commit each, reverted after the red capture):**
- M-R1: `resolve_duplicates` calls `free_chain(first)` on the retired name. Expected `resolve=one,freed`, FAIL.
- M-R2: drop the `first < 2` skip. Expected `rskip=bad` (one empty file loses its name), FAIL.
- M-R3: W2 back to `write_dir_entry_fields_if` (head and size only). Expected `fields=attr-only`, FAIL.
- M-R4 (M11): `0xE5` before the row move. On aarch64 the row reads public (owed); on x86 the step trace reads
  `rorder=bad`, FAIL.

**Not covered by a lane:**
- The owner-row move and the EL0 boot resolve. aarch64 compiles them only. They are owed to the same single
  kernel8-test run as R15-R18 once that lane's base red is fixed.
- The legs to add then: a U-fixture that moves an owned file across folders and reads the owner at the destination,
  and a boot with a planted duplicate pair that reads `[fat] resolve:` with `retired=1`.

## Kernel lines (serial, read with awk)

- `[fat] resolve: vol=<name> why=<dirty|boot|fixture> scanned=<n> pairs=<p> retired=<r> left=<l> freed=0 ::` (once
  per run).
- `[fat] resolve: first=<c> kept=<lba>:<off> retired=<lba>:<off> kind=<file|dir>` (per retired pair).
- `[fat] resolve: first=<c> names=<n> sizes=<a,b,..> left for a checker` (per left group).
- `[fat] resolve: vol=<name> skipped entries>65536 ::` and `[fat] resolve: vol=<name> skipped read-error ::`. If
  any read fails, nothing is retired.
- `[fat] move: owner row moved <old> -> <new>` (EL0, on `acl_move` success, witness builds only).

## Removed from R15

- **By-copy and its sequence, failure table, chain claim and copy.** Withdrawn because it:
  - needs free space and time proportional to the file;
  - loses writes made through an open descriptor (aarch64 `sys_write` writes in place, syscall.rs:7388);
  - cannot do folders.
- **The lost-chain reachability scan that frees clusters.** Withdrawn: it could free another OS's recoverable
  chains.
- **The move cut's `both-standing` wire line.** The resolve's lines replace it.

---

## Executor notes (exec-fatmove, cut 7012d3d8b; SR10271)

Built under CONDITIONS-R2.md (MOVEWIN half, M1-M12), which override the text above where they differ. The text above is
the design with the conditions' corrections folded in (M1, M2, M3, M4, M5, M6, M8, M11, M12, the planted name).

### Commits

- 61f4e8918 — §1-2: W2 copies bytes 11..32 (`write_dir_entry_copy_if`); `move_entry_at` / `rename_entry_at` take a
  step closure (M10), run after W1 (cross-sector) and before R1 (relocating long-name rename).
- bbe68f641 — §3: `fat_acl_move` / `fat_acl_rows` / `fat_slot_open` (aarch64 syscall.rs tail), `replace::acl_move`
  / `acl_rows` / `slot_open` / `slot_names`; `FatBackend::rename` moves the row inside the step and decides by the live
  names after it (M9).
- 69aa29cd8 — §4: `FatFs::resolve_duplicates`, the EL0 boot resolve in `u7_launcher` (M2), the removable resolve
  task (M7), the witness plant on aarch64 (M11).
- b59cffcad — the x86 legs on the FATREPLACE line and the spec REQUIRE.

### Where each condition lives (file:line at b59cffcad, paths under unaos/crates/kernel/src/)

- M1 retire order: fs/fat.rs:7622-7633 (`m` row move, `e` 0xE5 + `lfn_retire_prior`, `c` retired row clear).
- M2 EL0 placement: arch/aarch64/syscall.rs:16312, right after `atr_maybe_boot_rebuild()` in `u7_launcher`.
- M3 x86 only: fs/removable.rs:268 (`#[cfg(target_arch = "x86_64")]`); the design text says x86 only.
- M4 what is a pair: fs/fat.rs:7446 (`resolve_fields_match`: 11..18 and 20..32), :7620 (rows differ -> left).
- M5 folder `..`: fs/fat.rs:7602 (0 maps to the root key; same-parent folders keep the lower slot).
- M6 lock order: fs/fat.rs:7459 (`vol_lock` for the run), :7614 (`ns_hold` per pair), then DIR inside
  `resolve_retire_if`.
- M7 removable task: fs/removable.rs:269 (resolving before MOUNTED, spawned task), :682 (`RESOLVING`), :688
  (`resolve_task` publishes the mount after the resolve).
- M8 Sdhc: residual, stated above; QUEUE SDHCRESOLVE.
- M9 stub withdrawn after the row copy: fs/vfs.rs:1608.
- M10 the step: fs/fat.rs:3795 (`move_entry_at`), :3832 (after W1), :6566 (`rename_lfn_in_dir`, before R1),
  :3741 (`rename_entry_at`); fs/vfs.rs:1594-1597.
- M11 legs: fs/fat/replace.rs:1598 (`movewin_r2`: rowmismatch, rdir and the others); arch/aarch64/syscall.rs:28230,
  :28249 (`movewin_plant`, `movewin_plant_check`, owed to kernel8-test).
- M12 cut table: in the design text above (resolve cuts and the W1 stub row).

### Changed from the design, and why

- The durable owner row (`native_acl_write`) is written to the kept/destination slot only when it is in the root:
  the boot rebuild resolves root names only (`find_located`). Elsewhere the row is RAM only, as for any non-root
  owned file today.
- `fat_acl_move` writes owner and grants in one `native_acl_write`, not `native_persist_create` then
  `native_persist_grants` (the grants write needs a RAM row that does not exist yet).
- An extra "left" reason, `open`: a pair with a live descriptor on either slot is left. main.rs spawns EL0 demo tasks
  before `u7_launcher` (main.rs:565 and after); I did not trace them all, so the boot resolve cannot assume no
  descriptor exists (M2's "before the first EL0 spawn" is not met for those spawns).
- The `rename_lfn_in_dir` step runs before R1, not between R1 and R2: R1 and R2 share one DIR hold.
- M-R4's red is the aarch64 row reading public, which no x86 lane can show. On x86 the resolve logs its steps through
  a witness-only trace (`replace::rtrace`), and `rorder=ok` requires every retired pair to read `m`, `e`, `c`.
- `rowmismatch` on x86 uses a witness-only "rows differ" answer (`fx_rows_differ`): x86 has no owner table.
- Resolve cuts with rows on both slots stay on a failed retire; there is no undo (stricter).
- x86 boot FAT (Default) is not resolved (read-only for every principal); only the fixture calls it there.

### Not run, owed

- aarch64: every leg (MOVEWIN-OWN planted pair, M-R4's public row, the owner-row move through `FatBackend::rename`).
  Owed to one `./arroyo kernel8-test` run. Only type-checks ran.
- The removable resolve path (a dirty USB stick) is not exercised by any lane.
- x86 Sdhc: not resolved (SDHCRESOLVE).

### What ran, at b59cffcad

Type-checks (CARGO_BUILD_JOBS=4): x86 `--features witness` rc=0; x86 default features (no witness) rc=101: `cannot find type AtomicU32` at
fs/fat.rs:7109 (`static DIR_DEPTH`, FATREPLACE R14's tail; the import at fs/fat.rs:62 is cfg'd on aarch64 or witness).
That line is the same at the cut 7012d3d8b, so it is a base red, not fixed here (QUEUE X86NOWITNESS); aarch64 `baremetal,witness` rc=0;
aarch64 `baremetal` rc=0.

The lane, ONCE: `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`, rc=1, completion=complete, wall 301.1 s (not
truncated). Serial: lane-testfat-sf-serial.log. The FATREPLACE line, verbatim:

```
:: FATREPLACE: writes=13 publish_at=4 cases=52 replaced=33 kept=16 unsure=3 mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 lost_clusters=90 lost_max=6 reader_leg_lost=0 create_writes=5 create_cases=20 created=1 create_kept=16 create_unsure=3 create_mixed=0 create_lost=30 contended=blocked nametie=true fence=true fence_attempts=2 xclaim=ok xclaim_claims=800 xclaim_dup=0 spacer=true stagechoice=true dirrace=ok lostpub=ok stalewriters=ok,ok,ok claimfault=ok alias=same movewin=one,withdrawn,dup,withdrawn,withdrawn,dst resolve=one,nofree rorder=ok rskip=ok rcross=left fields=same rowmismatch=left rdir=one barrier=issue-order-only order=issue-order-only src=global caller=trash:ok -> PASS ::
```

The resolve lines:

```
[fat] resolve: first=83709 kept=86758:64 retired=86759:64 kind=file
[fat] resolve: vol=global why=fixture scanned=143 pairs=1 retired=1 left=0 freed=0 ::
[fat] resolve: first=83711 names=2 sizes=15,15 left for a checker reason=rows
[fat] resolve: vol=global why=fixture scanned=143 pairs=1 retired=0 left=1 freed=0 ::
[fat] resolve: vol=global why=fixture scanned=145 pairs=0 retired=0 left=0 freed=0 ::
[fat] resolve: first=83714 names=2 sizes=15,16 left for a checker reason=group
[fat] resolve: vol=global why=fixture scanned=147 pairs=0 retired=0 left=1 freed=0 ::
[fat] resolve: first=83717 kept=86771:64 retired=86774:32 kind=dir
[fat] resolve: vol=global why=fixture scanned=161 pairs=1 retired=1 left=0 freed=0 ::
```

rc=1 is the fault-text gate on reds that are not this work: VERDICTS, HELPVERB, TSTE vfsroute.refuse, X86BIND,
zeolite, TESTF (known base reds), and `:: SERWIRE: FAIL — filled=8 capped_drains=1 capped_b=0 want_b=201 ...`, which
passed in R14-R18's captures on this lane and is the serial-ring drain class written up in FIXTURE_FLAKES.md
(companion sighting; serial_ring.rs is not touched here). The spec replay of this capture against x86-fat.spec
(mbench --replay, run by hand on the same log) reads 26/41 REQUIRE with the FATREPLACE REQUIRE met; its red list
equals that of R18's capture (r18-testfat-sf-serial.log) except that R18's lacks the new FATREPLACE fields.

Not run: the whole `./arroyo check`; any aarch64 lane.

### Go-red mutations, each ONCE on the same lane, tree restored after each (git status 0)

| Mutation | Diff | FATREPLACE fields read | Verdict |
|---|---|---|---|
| M-R1 free the retired chain | mut-R1.diff | `resolve=one,freed` | FAIL |
| M-R2 drop `first < 2` | mut-R2.diff | `rskip=bad` (the walk grouped every empty file on cluster 0: `first=0 names=26 ... reason=group`) | FAIL |
| M-R3 W2 back to head and size | mut-R3.diff | `fields=attr-only` | FAIL |
| M-R4 0xE5 before the row move | mut-R4.diff | `rorder=bad` | FAIL |

Each run: completion=complete, wall 300.9-301.4 s. Under M-R3 `resolve=one,nofree` still read: that pair's stub was
created in the same second as the source, so the fields matched.

### REVIEW-R1 (PASS WITH CONDITIONS), carried

- Merged `exec-fatreplace` (a99848f93, the `DIR_DEPTH` AtomicU32 path) with `git merge`, no rebase.
- (1) fs/vfs.rs rename: the destination's copied row is cleared whenever the destination does not name the chain,
  whatever the source reads (before: only when the source still named it, so a replace-swapped source left a row on
  the withdrawn stub).
- (2) docs/SECURITY.md: an owned root file moved into a folder on the EL0 FAT volume is private only until the next
  reboot (SO35 class; QUEUE FATOWNERSUBDIR, a privacy defect). Moves are not refused (seat decision). fs/fat.rs
  `resolve_pair`: when only the retired slot has a row and it is the root slot of a root/folder pair, the root name is
  kept (the root row is the durable one).
- (3) unafs.rs K5B text and the vfs rename R16 comment now state the exception: NAMESPACE (IRQ-masked) is held across
  the owner-store writes; worst span per move or resolved pair: one journaled `native_acl_write` (plus one
  `native_acl_clear` if the RAM row fails) and one `native_acl_clear`, on top of the directory writes.
- (5) fs/removable.rs `resolve_overdue` (x86 main loop, every `service` pass, `try_lock`): a volume no task has taken
  10 s (`RESOLVE_START_MS`) after its hand-over is dropped from RESOLVING (its name freed), refused until replugged,
  and said: `[volumes] not mounted /volumes/<n> reason=resolve-task-never-ran ... :: The disk could not be checked and
  was not mounted.` plus the notification "Disk not mounted" / "The disk could not be checked and was not mounted.".
  Read: `video::notify` is queue-only, no heap, no `wm` ("from anywhere", video/mod.rs:1258); `witness()` reads
  atomics, takes MOUNTED and REFUSED (not held by the task at the call) and with `login` reads the users store through
  `store_mount` (FAT reads a task may block on). Both are callable from the task. The dirty-stick leg stays owed
  (REMRESOLVELEG); `resolve_overdue` is exercised by no lane either.
- (6) the cut tables above name the stale durable row and its fail-closed adoption.
- (7) aarch64 legs stay owed (MOVEWINARM).
- Type-checks at 4b25b76ee: x86 plain (`ehcihid,kbdwit,sdw,sdhcblk,smolnet,sdwrite`, the set `./arroyo state`
  prints for an env with no UNAOS_* knob, which esp-x86 builds), x86 `witness`, aarch64 `baremetal`, aarch64
  `baremetal,witness`: rc 0 each, 0 errors, no warning in the files of this branch.
- The lane ONCE at 4b25b76ee (`UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`): completion=complete, wall 301.0 s,
  rc=1 on the six known base reds only (VERDICTS, HELPVERB, TSTE vfsroute.refuse, X86BIND, zeolite, TESTF); SERWIRE
  passed this time. Serial: lane-r1-testfat-sf-serial.log.

```
:: FATREPLACE: writes=13 publish_at=4 cases=52 replaced=33 kept=16 unsure=3 mixed=0 reader_mixed=0 desc_mixed=0 desc_reverts=0 stale_refused=1 clobbered=0 lost_clusters=90 lost_max=6 reader_leg_lost=0 create_writes=5 create_cases=20 created=1 create_kept=16 create_unsure=3 create_mixed=0 create_lost=30 contended=blocked nametie=true fence=true fence_attempts=2 xclaim=ok xclaim_claims=800 xclaim_dup=0 spacer=true stagechoice=true dirrace=ok lostpub=ok stalewriters=ok,ok,ok claimfault=ok alias=same movewin=one,withdrawn,dup,withdrawn,withdrawn,dst resolve=one,nofree rorder=ok rskip=ok rcross=left fields=same rowmismatch=left rdir=one barrier=issue-order-only order=issue-order-only src=global caller=trash:ok -> PASS ::
```
