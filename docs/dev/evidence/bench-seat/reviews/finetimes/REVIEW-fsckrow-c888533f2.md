# Review: fsckrow-join.patch (c888533f2), second look

Read against `exec-join-stage` = f5a706745 (still the tip). Everything here was READ; nothing was built or run.
"patch L<n>" is a line of `docs/dev/evidence/finetimes/fsckrow-join.patch`. Other line numbers are the stage's, before the patch.
Short names: `fs.rs`, `fsck.rs`, `versions.rs`, `codec.rs` = `unaos/libs/fs/unafs/src/`; `k/` = `unaos/crates/kernel/src/`.

## Verdict

| When | Verdict |
|---|---|
| First-boot tree | **After the boot** |
| After the boot | **Yes, with cures** H1, H2 and M1 to M4 |

- I found no healthy volume (new, copied, grown, keyed, with snapshots, after a power cut) that newly reads "not clean" or is refused at mount.
- What the patch mends in repair does not matter to the first boot: nothing in the kernel runs repair.
- It does change the kernel's write road and every owner walk. That part has been type-checked for x86_64 only, and M1 there can shut every user out on damage that is survivable for reading today.
- Until it lands: do not run the unpatched host tool with `--repair` on that disk.

## 1. The first look's findings

| Finding | State | Deciding lines |
|---|---|---|
| H1 folder or system inode never writable | **CLOSED** for stray bytes. The rest is refused, and `--accept` reopens a folder. No way through the tool for inodes 2 to 4 (M4) | patch L1385-1391, L1488, L468, L417-458 |
| M1 a snapshot's damaged record | **CLOSED** for the inode records. The list of snapshots itself is open: **H1** | patch L1200-1222, L1240-1268, L1009-1015 |
| M2 the advice costs a healthy file | **IN PART.** `--forget` frees nothing, both paths are printed, "copy out first" is said. After a plain delete the healthy file is stuck (M2) | patch L75-83, L390-407, L1000-1007 |
| M3 snapshot over an unread inode | **CLOSED** | patch L673-677 |
| M4 pointer damage that parses | **NOT CLOSED** in the kernel's roads (not claimed). Repair now sees it | `fs.rs:4908-4920`, `6040`, `6101-6105`, `6186-6197` |
| M5 a leak behind a sparse file | **IN PART.** Now stricter (any leak anywhere holds it), but `--accept` is a way on | patch L997, L1018-1021 |
| L1 rmdir's own release | CLOSED | patch L571 |
| L2 checks not made shown as zero | CLOSED | patch L126-128 |
| L3 exit code 0 when not clean | CLOSED | patch L137-139 |
| L4 damaged rows not printed after repair | CLOSED | patch L117 |
| L5 cost of the dry run | NOT CLOSED, a little more: folder contents are read in the walk as well | patch L1298-1300, L1336 |
| L6 readers that saw "no row" | CLOSED for `get_attribute`. `native_own_row` (`k/fs/vfs.rs:5732`) still reads doubt as none; no opening found | patch L521-523 |
| L7 NUL in a name | CLOSED | patch L686 and its four callers |
| L8 ledger rows, records text, wall registry | NOT CLOSED: the patch says so itself (its line 3) | |
| **NEW FAULT** | **H2**, M1, M2 (second half), M3 | below |

**Patch against the commits.** Every added line of the touched source files is also in the branch's files at c888533f2, except three lines in `inode.rs` that write the constant 24 and the tag `UNAFSNS1` out, because the stage has no times trailer. Left out:
- 9edb7a51c, b88fce08b, d8289f977, 59b68b88b: only lines the branch itself replaced later. One is worth knowing: b88fce08b made a bad piece list of a row stored apart mark the inode `unread`. That was dropped (the comment at patch L356 gives the reason). fsck still catches it (patch L1296); a kernel delete does not (L1).
- Ledger, `unafs-records.md`, `kernelwall.registry`. No effect on behaviour. The branch raises the ceiling of `fs/unafs.rs` to 185490; the stage has 180243, so the wall gate will probably ask.
- The installer's own log line (e230f51b9). c96836558 took it out again in favour of the warning inside `fsck` (patch L923).

## 2. HIGH

**H1. Repair frees every snapshot's blocks when the LIST of snapshots is damaged.**
- Where: `snapshot_index()` (`fs.rs:5377-5385`) decodes with `codec::deserialize`, which ignores bytes left over (`codec.rs:500-504`). Used at patch L1200.
- What happens: the list begins with its count. If that sector reads as zeros, or the count's one bit flips (1 to 0), the list reads as empty, without an error. Inode 3 itself is whole, so nothing is marked. All blocks that only snapshots name count as "leaked". Unless some file happens to have a hole, nothing is in doubt, and repair frees them (patch L1098).
- How a person meets it: `snap create`, a bad sector, `fsck --repair`. It reports success, the volume is clean, every snapshot is gone. The unpatched tree does the same; the patch claims the rule and does not cover this book.
- Cure: these lists are always written with exact length (`fs.rs:6203-6216`). In the walk, for a folder's contents and for inodes 3 and 4, use `decode_prefix` and call it damage when the length read is not `inode.size`.

**H2. A damaged file with kept versions, taken away as advised, shuts repair for good.**
- Where: `decide` clears the inode's slot (patch L404-406) and `release_inode` does the same for an unread one (patch L545-552). Neither removes the file's row in the version ledger; the normal road does (`versions.rs:540-551`).
- What happens: at the next walk the ledger says "inode N keeps n versions", no ring has them, and `settle` marks N as short (patch L908-913) without asking whether N still exists. The file's own blocks are now without an owner, so `lowers` is true and N becomes damaged (patch L1018-1021). Repair writes nothing.
- No way on: N has no path, so `--accept` and `--forget` cannot name it, and `accept_record(N)` would answer NotFound. The ledger is only rebuilt by a repair that is not in doubt.
- How a person meets it: the kernel keeps versions on its mount (`k/fs/unafs.rs:4362-4369`), so a saved-over document has them. They follow the printed advice for one damaged document. From then on the tool says "may have lost a part: inode N (no name)" for ever, the blocks stay lost, and the volume is never clean, so it cannot be installed from either. Nothing more is lost.
- The tests miss it: the ones that delete or forget use files without versions.
- Cure: in `settle`, skip ledger rows whose inode is not in the map; and drop the row in `decide` and in the unread branch of `release_inode`. Test: `rich` file, one flip, forget, repair, clean.

## 3. MEDIUM

**M1. A doubt on the ROOT folder shuts every user out of all their files.**
- Where: `sealed_above` walks from every object up to the root, and now answers Doubt for any level whose record is `unread` (patch L242, before the root test at `k/fs/unafs.rs:7569`). `sealed_by_path` is the same (patch L252).
- What happens: with the root inode `unread` (point 5) and no owner row left in it, every read and write by anyone but the kernel is refused, also in a home that has a good owner row of its own. Unpatched, the root read as "not set aside" and reading went on.
- Cure: the root can never be a set-aside home: test for `ROOT_INODE_ID` first in both walks. `unsealed_row` already stops at the nearest row.

**M2. A block counted too low stays free to be overwritten, and its healthy owner cannot be cleared.**
- Where: patch L1000-1007 marks the owner of every such block as damaged. `accept` only clears `short` and `versions` (patch L996-999), before that loop.
- How met: file B's pointer was flipped onto A's block, and someone deleted B in the running system. A's block now counts 0, B's true block is leaked. fsck holds and names A. `--accept A` changes nothing; for a file only `--forget A` helps, for a folder nothing does. Meanwhile the kernel can hand A's live block to the next write. The old repair would have raised the count.
- Cure: raising a count is always safe, so do it even when in doubt; and let `accept` clear an inode whose only fault is a low count.

**M3. A folder whose CONTENTS read as empty is called clean.**
- Where: the same loose decode, patch L1336. A zeroed first sector gives "no entries". The children are still in the inode map, so nothing leaks; `parent_link_faults` (`fsck.rs:378-406`) only walks down from names; the name index check trusts the child's own stored name (`nameindex.rs:212-220`).
- How met: the copied `/home` lists nothing, the installer's check says clean, the install goes through. Not new, but it is the "false clean" the gate exists for.
- Cure: the exact length of H1, and: an inode with a parent that no folder entry names is a finding.

**M4. System inodes 2 to 4, and folders that do not parse, have no way out through the tool.**
- `--accept` takes paths only (patch L13, L101-103), but the tool prints "system inode 2" (patch L51). The crate can accept them and is tested so. `--forget` refuses folders (patch L394-396), and `--accept` fails on a record that does not parse (patch L418) or a folder with contents missing (patch L430-432). One such folder holds repair for the whole volume.
- Cure: `--accept-inode <n>`, and a forget for a folder that cannot be read (its children then need new names).

**M5. One harmless stray bit now stops an install, and the OS offers no remedy.**
- Where: `is_clean` needs `stray_inodes` to be empty (patch L781). The author's own probe shows the unpatched check calls a flipped bit in the root's zeros CLEAN, and the tool says "nothing is lost".
- How met: "fsck of the copy: NOT clean" (`k/install/selfinstall.rs:1159-1162`). Repair exists only on a host. Any change to that folder would mend it, but nobody tells the person.
- Not a healthy volume, so not a false alarm in the strict sense. Cure: the installer accepts "only stray", or lays those inodes down fresh on the copy.

## 4. LOW

- **L1** Deleting or changing a row stored apart whose piece names block 0 (or 1) lowers the count of the superblock or root block: `decref_extents` (`fs.rs:6186`) has no guard, the drain has one (`fs.rs:6103`). Needs one unlucky flip. Cure: the same guard in `decref_extents`.
- **L2** `--forget` and `--forget-snapshot` take away HEALTHY files and snapshots too, without a question, in a commit that stands even if the repair is then held (patch L931-934). Cure: refuse what fsck does not name.
- **L3** A count that is too HIGH on a block that has an owner is still not in the report (`lowers`, patch L990, is not kept). fsck says clean and a repair lowers it silently. Cure: count it.
- **L4** When fsck ends in an error, no reason is logged (patch L921-925 warns only on a report); the installer says "fsck errored".
- **L5** An unreadable snapshot map with nothing else damaged is still a bare error that does not name the snapshot (patch L1204-1208), though `--forget-snapshot` would cure it.
- **L6** Saving over a file whose record does not parse still fails: `read_doomed` is used by unlink and forget only, not at `fs.rs:5122`.
- **L7** With an unread old file, `versions_carry` keeps no version and says nothing (patch L1570).
- **L8** `accept` drops a bad row stored apart but leaves its index entry (patch L434-438); only entries of dead inodes are scrubbed.

Counts: HIGH 2, MEDIUM 5, LOW 8.

## 5. The rule: books and freeing roads (question 2)

| The book | Used? |
|---|---|
| Folder entry names an id with an empty slot | Yes, damage (patch L1334-1339), live and in snapshots |
| Folder entry's kind against the inode's | Yes (patch L903-907) |
| Reference map: counted, named by nobody | Yes, with any inode that can have lost a piece (patch L1018) |
| Reference map: named more than counted | Yes, once some other count would go down (patch L1000) |
| Version ledger | Yes, and too eagerly (H2) |
| Child's own parent and name against the folder | Only for children the folder names (M3) |
| Number of inodes | There is no such figure beyond the root's `next_inode`. Slots are covered by a checksum per leaf on v7 (`fs.rs:1816`), not on older maps |
| List of snapshots | Believed blindly (H1) |

If a slot reads empty AND no folder names it, the file's blocks are freed. On v7 that needs two faults, one of them past a checksum.

| Freeing road | Behind the rule? |
|---|---|
| Repair | Yes, except H1 |
| `decide` (accept, forget) | Frees nothing itself |
| Drain at mount | No: it obeys its queue (`fs.rs:6101-6105`). New queues leave out unread inodes |
| Snapshot drop | For unread and unparsed records, yes; for a pointer that parses but is wrong, no |
| Delete, save over, rmdir | For unread, yes; for a wrong pointer, no (first look's M4) |
| Write, truncate, attribute change | `write_inode` refuses an unread inode and the change is undone |
| Garbage collection, orphan cleanup | None in the crate. The kernel's `/var/orphans` uses ordinary named files and ordinary deletes |

- Block named only by a record that could not be read: held. By a snapshot: held, except H1. By two records: both named, held; `--forget` keeps the other's block.
- Damaged reference map: on v7 a bad leaf is an error (checksum) and nothing is written. On older maps a zeroed leaf reads as "counted too low": raised if nothing else would go down, else every owner in it is called damaged (M2).

## 6. False alarms (question 3)

| Volume | Result |
|---|---|
| Written by older code | Fine. The inode block is always zeroed before it is filled (`fs.rs:3082`, `3092`), so there is no old garbage. The piece count must equal the contents only for folders and system inodes, whose every writer does that (`fs.rs:6203`) |
| v3 to v5, no trailer | Fine: `bare` asks for a v6 volume (patch L1285) and only counts when a count would go down |
| Just grown, or a grow cut short | Fine: blocks past the volume are skipped; the new map's own blocks are counted once and named once |
| With snapshots | Fine: the new walk names what `snapshot_create` counted, once per version |
| Fresh from mkfs | Fine: kinds and sizes match `fs.rs:1454-1481` |
| After a power cut | Fine: abandoned blocks count 0 in the old map and nothing names them |
| Sparse file | Fine alone. With any real leak on the volume, repair is held and names it (M5 of the first look) |
| Deleted while open | Fine: it is moved to `/var/orphans` and has a name |
| Keyed | Fine: the check sits above the cipher and reads the same records |
| Times trailer of a later build, no versions | Fine (patch L1388). With versions behind it the inode reads as damaged unless the volume carries an unknown ROCOMPAT bit. The first-boot tree has no such volumes; do not take a disk written by exec-finetimes back to it |
| Mount | I found no new refusal of a healthy system volume. New errors need a hole in an inode's own metadata, or an unread queue inode with a waiting queue |

## 7. `--accept` (question 4)

- It accepts the record as it reads now: holes are holes, false pieces and bad rows are dropped, what is missing is given up. If the rows can have been cut and no owner is left, the owner becomes the kernel.
- By accident: hard. It needs `--repair` and a path (patch L13). On a healthy inode it changes nothing by itself. But it withdraws that inode's claim, so its lost pieces are freed by the repair that follows. That is its meaning, and the tool's text says it ("what is missing of it is given up").
- It frees nothing itself; the repair after it does.
- Nothing in the kernel calls `repair_with`, `decide`, `fsck(true)` or `recover` on a real volume.

## 8. The six flips of the root inode (question 5)

- Field: the low byte of the piece count (byte 20 of the block). By my reading the six are bits 2 to 7, which turn 1 into 5, 9, 17, 33, 65 or 129. The false pieces are then made of the attribute counts and the trailer. Bits 0 and 1 most likely make a record that does not parse at all.
- What a person sees: nothing can be created, renamed or deleted in the root folder ("damaged inode record: it is not rewritten"). And because of M1: no user can open anything, though the kernel can.
- Refusing the write is right. The second false piece starts at block 0 and has a trailer's tag as its length. By reading, the unpatched kernel would release those pieces on the first create (`fs.rs:6214`, `6186-6197`), which lowers the count of every block on the volume. Refusing the READ of other people's files is not right (M1).
- `--accept /` keeps pieces up to the folder's size and drops the rest, so it should reopen it. The author's test says it does.

## 9. The owner row as doubt (question 6)

| Reader | On doubt |
|---|---|
| `unsealed_row`, `sealed_above`, `sealed_by_path` (patch L214, L219, L232-252) | Doubt: all but the kernel refused, for the object and all below it |
| `sysleaf::owner_is_kernel` (patch L165) | Error "owner", not "foreign". So a damaged `USERS.DAT` does not read as "no accounts" |
| `read_beside` (patch L262) | Damaged |
| `native_acl_row_of`, scan (patch L183-197) | Error; one bad row fails the scan, so nobody's file turns public |
| `get_attribute` on `owner` and `grants:` (patch L521) | Error; `store_file_refused` then holds instead of adopting (`k/fs/rootacl.rs:295`) |
| Host tool, `cat` as a user (patch L148) | Refused |
| `native_own_row`, left out | Reads none; no opening found |

- A busy disk: the row check looks at a record already in memory and cannot be busy. A busy read during the walk still ends as Doubt inside the call, but the hold sees the busy flag and runs the call again (`k/fs/unafs.rs:972-994`), as before. Doubt is never cached. The two added reads (`get_attribute` when no row is found, a long name in the ACL scan) go the same road.
- Sign-in reads its store as the kernel and should not be shut by a doubt higher up. The session's own files are (M1).

## 10. Kernel side (question 7)

- Yes, it changes the kernel: every inode read also scans the rest of its 4 KiB block for bytes that are not zero (patch L1385-1391). I expect that to be small beside a disk read, but nobody measured it, and the owner walks read one inode per level.
- One more inode read for each `get_attribute` of an access row that is absent; one more read per row in the ACL scan.
- New refusals: any write of an unread inode; a snapshot over one; names with a NUL.
- At mount of the system volume: none on a healthy one.
- Memory of the walk: each entry is 4 bytes larger, but the second set of all blocks is gone. A volume with snapshots holds a second map while one is walked. Not measured.

## 11. Does it apply (question 8), guarded files (question 9)

- The nine changed files have in the stage exactly the blob ids the patch was made against (`bfbee7cd3`, `14d6cdffe`, `9d1b4dcb1`, `ebe98002e` and so on). The four tests are new files. No hunk should fail.
- `exec-storage-boot1` (KEYCOPY) does not touch the crate or the tool. It changes `k/fs/unafs.rs` in other places; its insert in `read_beside` ends a few lines above the patch's hunk there. Only offsets, by reading.
- Guarded files: none touched.

## 12. Judgement (question 10)

- For taking it now: a garbled piece list is no longer written back or released by the kernel, and an unreadable owner row no longer reads as public. Both need a damaged disk.
- Against: the installer's gate already refused all 43 damaged cases without the patch; repair is not run by anybody on that boot; the kernel part has not been booted; M1 and M5 are new ways for small damage to stop a session or an install.
- So: after the boot, with H1, H2 and M1 to M4 cured. M5 is a choice for the install builder. If the owner wants the kernel's part earlier, M1 is the one cure it must not go without.

## Open points

- That the patched kernel boots: not shown by anyone. aarch64 was not type-checked on the stage with this patch.
- H1, H2, M1, M2 and M3 are from reading; each wants a small test that is red first.
- Time and memory of the dry run on the real system volume.
- Whether any script outside the tree relied on `unafs fsck` ending with 0 on a volume that is not clean. I found none in the tree.
- Which exact bits the six flips are is my derivation, not the author's output.
