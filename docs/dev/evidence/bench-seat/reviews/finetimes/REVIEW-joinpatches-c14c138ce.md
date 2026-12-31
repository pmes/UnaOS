# Review: fsckfree-join.patch and rowdoubt-join.patch (c14c138ce)

Read against `exec-join-stage`, first at a53f4a7b6. The branch moved during the review to bd6b0474a; none of the files these patches touch changed in between.
Line numbers are the staging tree's, before the patches. "patch L<n>" is a line of the patch file.
Short names: `fs.rs`, `fsck.rs`, `inode.rs`, `versions.rs` = `unaos/libs/fs/unafs/src/`; `k/` = `unaos/crates/kernel/src/`.

## Verdicts

| Patch | Into the first-boot tree |
|---|---|
| fsckfree-join (SR10912) | **After the boot**, with cures H1, M1, M2, M3 |
| rowdoubt-join (SR10913) | **After the boot.** It needs the first patch (`Inode::unread`, `damaged_inodes`), so it cannot go alone. By itself it reads sound |

Why, in short:
- On a healthy fresh volume neither patch changes an answer, as far as I can read. So the first boot gains nothing from them there.
- On a volume with one damaged directory or system inode, the first patch adds a refusal to the KERNEL's ordinary writes, with no way out (H1). The present kernel reads and rewrites the harmless form of that damage without trouble.
- What the first patch protects against needs a person to run `fsck --repair` on the host. Until it lands: do not run the unpatched host tool with `--repair` on that disk. A dry run writes nothing beyond what the mount's own drain writes.
- One premise needs correcting. Nothing runs REPAIR by itself, but the installer does run the DRY RUN and gates the install on it (`k/install/unafsmirror.rs:171-177`, `:183-191`; `k/install/selfinstall.rs:1157-1166`, `:1232`, `:1337`). So the first patch is on the install road.

## HIGH

**H1 (fsckfree): a damaged directory or system inode cannot be written, and there is no way out.**
- Where: the new refusal in `write_inode` (patch L101-104, at `fs.rs:3040`), with `owner_lost` (patch L598-601).
- What happens: any non-zero byte 24 or more bytes after the last part of an inode block sets `unread`. That includes a flipped bit in the zero padding, which is most of the block of a small inode, and which costs nothing today: the next write lays the block down fresh. After the patch that inode is never written again.
- For a directory, every create, delete and rename in it rewrites the directory's inode (`fs.rs:4699`, `4875`, `5151`, all through `rewrite_data_inner`, `fs.rs:6203-6216`), so all are refused. Its children cannot be deleted or moved out, so it can never be emptied for `rmdir`.
- For the catalog inode, `index_apply` (`fs.rs:6644-6646`) fails, so nearly every create, delete or attribute change on the volume fails. For the reclaim inode (4), a waiting queue makes the MOUNT fail: `reclaim_drain()?` at `fs.rs:1555` reaches the same refusal.
- The tool's advice ("delete these files, then repair", patch L20) cannot be followed for any of these.
- How a person meets it: one flipped bit in the inode of `/home` or `/system`. The first-user form or a settings change cannot be saved, and `fsck --repair` refuses for ever.
- Cure: tell harmless remnants from lost parts. When the record's own lists are whole (no short list, no ownerless blocks), let a rewrite or a repair clear the padding. At the least exempt directories and ids 1 to 4 when `size` is covered by `chunks`, and give the tool a verb that does it.

## MEDIUM

**M1 (fsckfree): repair can still free blocks that only a snapshot's damaged record names.**
- Where: the snapshot part of `reachability_counts` (patch L501-516) and the short-block rule (patch L323-330).
- Live inodes get the claim, hole and short-list checks (`walk_inode`). A snapshot's inodes get only the `unread` check. If an extent of a snapshot-only inode is flipped to a free block, that block is counted under id 0, and id 0 is skipped by the rule. If the extent's length shrinks, no `ends` entry exists. In both cases the true blocks read as leaked, no doubt is raised, and repair frees them.
- How met: `snap create`, edit the file, a flipped bit in the old inode, `fsck --repair`. The old version is lost.
- Cure: run the same claims and `ends` over snapshot inodes, and treat a short block with id 0 as a damaged snapshot when any count would go down.

**M2 (fsckfree): the printed advice can cost a healthy file.**
- Where: `claim` (patch L233-246) marks BOTH inodes that name a block; the tool prints both as bare numbers and says to delete them (patch L18-20).
- If file B's pointer was flipped onto file A's block, deleting B takes the full `release_inode` (B parses, so `unread` is false), and A's block count goes from 1 to 0. The block is free while A still names it, and the next write may take it.
- Cure: do not decref a block another inode names; print paths, and say which of the two is contradicted by the map; advise copying both out to ANOTHER disk first.

**M3 (fsckfree): a snapshot made over an unread inode can later free live blocks.**
- Where: `snapshot_create_inner` at `fs.rs:5608` still calls `snapshot_reach`, which now skips everything but the inode's own block (patch L145-148).
- If the bit reads right later (a bad read, or a mended bit), `snapshot_drop` lists the full set (`fs.rs:6040`) and drops references that were never taken. The unpatched tree has a smaller form of this.
- Cure: `snapshot_create` calls `snapshot_reach_seen` and refuses when `whole` is false.

**M4 (not closed by either patch): pointer damage that parses.**
- An extent whose physical block was flipped to another in-range block is not `unread`. Deleting, overwriting, truncating or dropping a snapshot of that file frees the wrong block, on the kernel too, with no repair run: `fs.rs:3362`, `3802`, `3817`, `3954`, `4908-4920`, `5010-5018`, `6214`.
- The queue is the same: `fs.rs:6101-6105` frees whatever numbers the queue's data holds, checked only against the volume's range.
- This is old behaviour. It needs a checksum over the inode record and over the queue.

**M5 (fsckfree): a real leak behind a healthy sparse file is taken for damage.**
- Where: `short_of` plus the `None => true` arm (patch L256-264, L331-336). Any file with a hole, or that ends before its size, is marked damaged when the block right behind a piece is leaked.
- How met: a damaged file is deleted as advised, which leaks its blocks on purpose; a sparse file lies just before them; repair now refuses and names the healthy file.
- Cure: ask for a second sign (the leaked run's length fits the hole), or offer an explicit override by inode.

## LOW

- **L1** `rmdir_staged` has its own release body (`fs.rs:5008-5020`) and does not go through `release_inode`, so the new "own block only" rule does not hold for a directory. It frees only what the record names. Cure: call `release_inode`.
- **L2** The dry run on a doubtful volume prints zeros for checks it did not make (stale index, parent links, `versions kept=0 ledger=ok`), because the early return fills in defaults (patch L349-357). `tools/unafs/src/main.rs:1269` then runs `name_index_check`, which ends in an error when a record does not parse. Cure: print "not checked" and stop.
- **L3** The dry run never says "NOT clean" and still exits 0 (`tools/unafs/src/main.rs:1274-1276`); only the clean line is missing.
- **L4** After a successful `--repair`, damaged attribute rows are not printed: `print_damage` is called only in the doubt branch.
- **L5** With rowdoubt, fsck reads every attribute stored apart, on every run (rowdoubt hunk at fsck.rs `@@ -264`). The installer runs fsck two times through a sector-by-sector device (`unafsmirror.rs:157-163`), so it gets slower, and a refused allocation becomes "fsck errored" and a failed install. I have no measure of it.
- **L6** Readers of the row that rowdoubt leaves out: `get_attribute` answers "no such row" for an unread inode (`fs.rs:4812-4826`), and `k/fs/vfs.rs:2632-2636` turns that into `no-attr`. See question 3.
- **L7** A file name with a NUL inside would count as damage (`swallowed`, patch L599). The attribute calls refuse NUL (`k/fs/attrsys.rs:132`) and Linux paths are C strings; the crate itself does not check (`fs.rs:4666`). Cure: refuse NUL in `add_entry`.
- **L8** The code cites SR10912 and SR10913, but the ledger rows, the `unafs-records.md` text and any `kernelwall.registry` change are not in the patches. The gates may ask for them.

Counts: HIGH 1, MEDIUM 5, LOW 8.

## 1. Every path that frees

A mount with an EMPTY queue frees nothing (`fs.rs:6096-6098`), host and kernel alike. The kernel uses the same `mount`; `mount_view` never drains (`fs.rs:1567`). The kernel never calls `fsck(true)` or `recover`.

| Caller | After the patch |
|---|---|
| `rebuild_from`, from repair (`fsck.rs:250`) | Closed for live inodes. Open for snapshot-only records (M1) |
| Repair's earlier steps: scrub, relink, name reindex, ledger (`fsck.rs:208-237`) | Reached only with no doubt; a second walk precedes the rebuild |
| Mount drain and `reclaim_drain` (`fs.rs:1555`, `6094-6112`) | The drain itself is unchanged. New queues are made without unread inodes. A queue written by an older build, or damaged itself, is still obeyed (M4) |
| `snapshot_drop` (`fs.rs:6040`) | Closed for unread inodes; open for M3 and M4 |
| `release_inode`: unlink, replace, rename over (`fs.rs:4177`, `4879`, `5174`) | Closed for unread; open for a wrong pointer (M2, M4) |
| `rmdir_staged` (`fs.rs:5010-5018`) | Not routed through the new rule (L1) |
| Write, truncate, replace contents, directory and catalog rewrites (`fs.rs:3362`, `3802`, `3817`, `3954`, `6214`) | Closed for unread: `write_inode` refuses and the transaction unwinds. Open for a wrong pointer (M4) |
| Attribute set and remove (`fs.rs:4756`, `5347`) | The same |
| Old inode block and its index (`fs.rs:3055-3056`); undo of a failed encode (`fs.rs:3101`, `3144`, `3170`) | The first closed by the same refusal; the undo frees only blocks just allocated |
| Version ring: keep, remove, carry, release (`versions.rs:443`, `476`, `521`, `546`) | Closed for unread; a ring with a tail is now an error |
| Map and tree nodes: commit, migrate, B-tree (`fs.rs:2188`, `2491`, `7280`; `btree.rs:357-365`) | No inode record involved. Paged map leaves and tree nodes carry checksums (`fs.rs:1816`, `btree.rs:548`) |

There is no separate garbage collector or orphan cleanup in the crate. "Orphans" in fsck are index entries, not blocks.

## 2. False alarms, and what fsck says

- Mount: a healthy volume is not refused. The new checks in the read path (`no_hole`) match how index and version storage are written, from offset 0 without gaps (`fs.rs:6259-6292`). The writers zero the rest of an inode block (`fs.rs:3082`, `3092`).
- Clean volume: I found no false alarm, apart from L7. The author's SUITE.txt records the crate's suite on the patched base, 436 passed and 2 failed. The two failures are explained there: a test figure since changed, and a class table that staging has since filled in.
- New reasons for "not clean": a count too low, unread bytes, a ring with a tail, an undecodable attribute, an access row stored apart. Any of them now fails an install. I think that is right for a damaged source, but it is a new refusal.

| Case | Dry run | `--repair` |
|---|---|---|
| (a) clean | As now, "volume is clean", exit 0 | As now |
| (b) one unparsed record | Leaked 0, damaged inode numbers, blocks held, the advice; no clean line. Before: an error if the record did not parse, or a false "leaked" count if it only read short | Prints the damage, writes nothing, exits with an error |
| (c) real leak, all parsed | Leaked N, no clean line, exit 0 | Reclaims N as now, unless M5 applies |

## 3. Readers of the owner row, on doubt

| Reader | On doubt |
|---|---|
| `read_verdict` (`k/fs/unafs.rs:7331-7336`) | Refuses all but the kernel |
| `native_write_authz` (`k/fs/vfs.rs:1989-1993`) | Refuses all but the kernel. `rootacl::write_verdict` (`k/fs/rootacl.rs:54`) answers "not system" first, then this refuses on the same walk |
| Rename over (`k/fs/vfs.rs:2469-2471`) | Refuses, the kernel too |
| Linux open, write, rename, unlink (`k/arch/x86_64/linuxabi/sys.rs:317`, `842-911`) | Through the same rules: refused. I found no owner row read in `sys.rs` or `meta.rs` for stat, chmod or chown |
| Native apps (`attrsys` and the mount table) | The same rules: refused |
| apptrust, appres | They read their own keys at kernel authority, not the owner row (`k/fs/apptrust.rs:405`, `k/fs/appres.rs:189`) |
| `sysleaf::read` (`k/fs/sysleaf.rs:86-90`) | Now an error, before "foreign". For `USERS.DAT` that matters: foreign is read as ABSENT (`k/fs/users.rs:5573`), which can offer the first-user form on a machine that has accounts. An error does not |
| `read_beside` (`k/fs/unafs.rs:8660`) | Now "damaged", before "no such file" |
| Native ACL rows (`k/fs/unafs.rs:1559`, scan `1659`) | Error. One doubtful row fails the whole scan, so the aarch64 rebuild holds, as it already does for an unreadable inode |
| `native_own_row` (`k/fs/vfs.rs:5732`), left out | Reads doubt as no row. In the scratch trees that ends in a refusal (`pathauth_core/src/lib.rs:440`); a new kernel-made child gets no row and inherits the doubt. No opening found |
| `store_file_refused` (`k/fs/rootacl.rs:285-290`), left out | **Falls through to allowed**: an unread settings file with no owner row in view, in a `system` folder, is adopted. Needs damage. Cure: `get_attribute` answers an error for `owner` and `grants:` on an unread inode |
| `home_owner_of`, tree stamping, heldhome (`k/fs/users.rs:3874`, `k/fs/pathauth.rs:454`, `k/fs/heldhome.rs:72`, `574`), left out | Read "no row", try to stamp, and the stamp is refused by `write_inode`. For a kernel tree that is `tree-row-write`, a stamping failure |

Busy against doubt:
- The new doubts come from a record already in memory, so a busy disk cannot make one.
- A busy read inside the walk can still give a doubt within the closure, but the hold sees the busy flag and runs the closure again (`k/fs/unafs.rs:971-994`); when the tries run out the answer is Busy. A doubt is never cached.
- A device error that is not Busy gives a doubt, as before.
- So a busy disk should not close login, settings or the first-user form. Damage can: see H1.

Reach on a fresh install: owner values are short (`user:<name>#<uid>`, `system`, `kernel`) and only strings over 256 bytes are stored apart (`fs.rs:4759-4764`). I found no healthy volume on which the owner-row fault or its cure shows.

## 4. Do they apply to staging?

By content, yes. I compared the old side of every hunk with the staging files, the second patch on top of the first. Each hunk matches in exactly one place.
- Staging changed only two of the touched files. In `fs.rs`, 88e426f65 added one line in `ls_visit` (4376) and one in `query_limited` (6160), so later hunks sit 1 or 2 lines lower. In `k/fs/unafs.rs`, two lines near 307 and 343 were replaced in place, with no shift.
- No hunk is likely to fail. No hunk touches `ls_visit` or `query_limited`.
- `ls_visit` reads through `read_inode_via` (`fs.rs:4378`), so it does not pass `of_later_build`. It does not use `unread`, so nothing follows from that.

Patches against the commits:
- rowdoubt: the changed lines under `unaos/` and `tools/` are the same as in 59b68b88b.
- fsckfree: the same change as d8289f977, fitted to a tree without the file-times trailer. `apply_versions` returns its length itself, since there is no `apply_ns`; the constant 24 stands for `INODE_NS_LEN`; the test wants 278 blocks, not 279.
- Left out of both: the ledger rows and the `unafs-records.md` text (L8). It does not matter to behaviour.

## 5. Tests

Neither file compiles without its patch (new fields and functions), so "red" here means with the behaviour switched off.
- `fsck_free.rs`: the name-length, delete-then-repair, pieces, rich and snapshot tests should go red. The plain-file sweep should too, through a shortened extent length. The author reports the first fault on the unpatched tree.
- `row_doubt.rs`: the author says 3 of 4 go red. By reading, `a_record_not_read_whole_has_no_absent_rows` sets `unread` by hand and tests only `Inode::row`, not the decoder.
- Not covered: a damaged directory or system inode (H1), a snapshot-only record (M1), two files on one block then a delete (M2), a snapshot made over an unread inode (M3), a leak behind a sparse file (M5), and every kernel owner walk.

## 6. Guarded files

None touched, in either patch.

## 7. First boot, or after?

After, for both.
- For: a wrong repair loses data for good, and the owner-row cure closes a real opening (above all `USERS.DAT` read as absent).
- Against: both faults need a damaged disk; the first also needs a host command that can simply not be run; the owner-row fault does not arise on a fresh install. The cure adds a new refusal under every inode write the kernel makes, it has been type-checked but not booted, and H1 has no way out.
- If the owner wants the protection at once: build only the HOST tool from the patched tree, and leave the kernel's crate as it is for this boot.

## What I did

Read only: `git show`, `diff`, `log`, `grep`. No build, no test, no boot, no checkout. For question 4 I also ran one small in-memory text comparison of hunks against `git show` output; it wrote no file. Test results named here are the author's, from SUITE.txt.

## Open points

- The patched tree has not been built on the staging tip by anyone I can see; the author's run was on b40186400.
- aarch64 was not type-checked for the patched join tree (SUITE.txt).
- How long fsck takes on the installer's real volume with L5, and how much memory, is not known.
- Whether archive unpacking or another kernel-side road can make a name with a NUL (L7) I did not follow to the end.
- `exec-join-stage` is still moving; compare the touched files again before applying.
